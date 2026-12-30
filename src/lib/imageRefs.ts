/**
 * Imagens por referência (`![][image1]` + `[image1]: <data:...>`) e URIs
 * `data:` grandes no live preview.
 *
 * As definições são lidas do texto, linha a linha, e não da árvore do lezer:
 * o parser em segundo plano do CodeMirror para ~100 mil caracteres depois do
 * viewport, então as definições no fim de um arquivo grande nunca chegariam a
 * ela. A varredura completa acontece só na criação; depois, só nas linhas
 * alteradas. Quem consulta pode usar a árvore, onde ela existir, para
 * descartar falsos positivos (ex.: dentro de bloco de código).
 */
import { StateField } from '@codemirror/state';
import type { ChangeDesc, Text } from '@codemirror/state';

export type ImageDef = {
	/** Início da primeira linha e fim da última linha da definição. */
	from: number;
	to: number;
	label: string;
	/** Destino, já sem os "<>". */
	urlFrom: number;
	urlTo: number;
	/** Chave do cache de blob URL (só depende do conteúdo do destino). */
	key: string;
};

const SAMPLE_CHARS = 64;
/** Rótulo (até 999 caracteres) + recuo e "]:" cabem nisto. */
const HEAD_CHARS = 1100;
const DEFINITION = /^ {0,3}\[((?:[^[\]\\]|\\.){1,999})\]:[ \t]*/;

/** Normalização CommonMark de um rótulo já sem os colchetes. */
export function normalizeLabel(label: string): string {
	return label.trim().replace(/\s+/g, ' ').toLowerCase().toUpperCase();
}

/** Rótulo de um `Image` sem destino: `![alt][label]` usa o `LinkLabel` (com
 *  colchetes); `![label]` e `![label][]` usam o próprio texto alternativo. */
export function imageRefLabel(alt: string, linkLabel: string | null): string {
	const explicit = linkLabel ? normalizeLabel(linkLabel.slice(1, -1)) : '';
	return explicit || normalizeLabel(alt);
}

/** Chave barata de um trecho de `length` caracteres: comprimento e amostras do
 *  começo, do meio e do fim. `slice` usa posições relativas ao trecho. */
export function blobKey(length: number, slice: (from: number, to: number) => string): string {
	const sample = (at: number) => {
		const from = Math.max(0, Math.min(at, length - SAMPLE_CHARS));
		return slice(from, Math.min(length, from + SAMPLE_CHARS));
	};
	return `${length}:${sample(0)}:${sample(Math.floor(length / 2))}:${sample(length)}`;
}

/** Converte uma URI `data:` em Blob, ou null se ela for inválida. */
export function dataUriToBlob(uri: string): Blob | null {
	const comma = uri.indexOf(',');
	if (comma < 0 || !/^data:/i.test(uri)) return null;
	const params = uri.slice('data:'.length, comma).split(';');
	const base64 = params.length > 1 && params[params.length - 1].trim().toLowerCase() === 'base64';
	const type = params[0] || 'text/plain';
	try {
		if (!base64) return new Blob([decodeURIComponent(uri.slice(comma + 1))], { type });
		const binary = atob(uri.slice(comma + 1));
		const bytes = new Uint8Array(binary.length);
		for (let i = 0; i < binary.length; i++) bytes[i] = binary.charCodeAt(i);
		return new Blob([bytes], { type });
	} catch {
		return null;
	}
}

/** Destino que começa em `start`: `<...>` ou sequência sem espaços, seguido no
 *  máximo de um título. Devolve o intervalo sem os "<>". */
function parseDestination(text: string, start: number): { from: number; to: number } | null {
	let from = start;
	let to: number;
	let after: number;
	if (text[start] === '<') {
		from++;
		to = text.indexOf('>', from);
		if (to < 0) return null;
		after = to + 1;
	} else {
		const space = /[ \t]/g;
		space.lastIndex = start;
		to = space.exec(text)?.index ?? text.length;
		if (to === start) return null;
		after = to;
	}
	if (after < text.length) {
		const rest = text.slice(after);
		if (rest.trim() && !/^[ \t]+(?:"[^"]*"|'[^']*'|\([^)]*\))[ \t]*$/.test(rest)) return null;
	}
	return { from, to };
}

/** Definição que começa na linha de texto `text`, na posição `pos`. */
function definitionAt(doc: Text, lineNumber: number, pos: number, text: string): ImageDef | null {
	const match = DEFINITION.exec(text.length > HEAD_CHARS ? text.slice(0, HEAD_CHARS) : text);
	if (!match) return null;
	const label = normalizeLabel(match[1]);
	if (!label) return null;

	let line = text;
	let linePos = pos;
	let start = match[0].length;
	// o destino pode estar na linha seguinte
	if (start === text.length) {
		if (lineNumber >= doc.lines) return null;
		line = doc.line(lineNumber + 1).text;
		linePos = pos + text.length + 1;
		start = line.length - line.trimStart().length;
		if (start === line.length) return null;
	}
	const url = parseDestination(line, start);
	if (!url) return null;
	return {
		from: pos,
		to: linePos + line.length,
		label,
		urlFrom: linePos + url.from,
		urlTo: linePos + url.to,
		key: blobKey(url.to - url.from, (a, b) => line.slice(url.from + a, url.from + b))
	};
}

/** Definições que começam entre as linhas `first` e `last` (inclusive). */
export function scanDefinitions(doc: Text, first = 1, last = doc.lines): ImageDef[] {
	const defs: ImageDef[] = [];
	let number = first;
	let pos = doc.line(first).from;
	for (const lines = doc.iterLines(first, last + 1); !lines.next().done; number++) {
		const text = lines.value;
		const def = definitionAt(doc, number, pos, text);
		if (def) defs.push(def);
		pos += text.length + 1;
	}
	return defs;
}

/** Leva as definições ao documento novo relendo só as linhas alteradas (e uma
 *  vizinha de cada lado): o custo não depende do tamanho do documento. */
export function updateDefinitions(defs: ImageDef[], changes: ChangeDesc, doc: Text): ImageDef[] {
	const dirty: { first: number; last: number }[] = [];
	changes.iterChangedRanges((_fromA, _toA, fromB, toB) => {
		const first = Math.max(1, doc.lineAt(fromB).number - 1);
		const last = Math.min(doc.lines, doc.lineAt(toB).number + 1);
		const prev = dirty[dirty.length - 1];
		if (prev && first <= prev.last + 1) prev.last = Math.max(prev.last, last);
		else dirty.push({ first, last });
	});

	const kept: ImageDef[] = [];
	for (const def of defs) {
		const from = changes.mapPos(def.from, 1);
		const to = Math.max(from, changes.mapPos(def.to, -1));
		const first = doc.lineAt(from).number;
		const last = doc.lineAt(to).number;
		const hit = dirty.find((r) => first <= r.last && last >= r.first);
		if (hit) {
			// relida junto com o trecho alterado
			hit.first = Math.min(hit.first, first);
			hit.last = Math.max(hit.last, last);
			continue;
		}
		const shift = from - def.from;
		kept.push(
			shift
				? { ...def, from, to: def.to + shift, urlFrom: def.urlFrom + shift, urlTo: def.urlTo + shift }
				: def
		);
	}

	const found = new Map<number, ImageDef>();
	for (const r of dirty) for (const def of scanDefinitions(doc, r.first, r.last)) found.set(def.from, def);
	return [...kept.filter((def) => !found.has(def.from)), ...found.values()].sort((a, b) => a.from - b.from);
}

const byLabel = new WeakMap<ImageDef[], Map<string, ImageDef[]>>();

/** Primeira definição do rótulo (já normalizado) aceita por `accept`. */
export function findDefinition(
	defs: ImageDef[],
	label: string,
	accept: (def: ImageDef) => boolean = () => true
): ImageDef | undefined {
	let index = byLabel.get(defs);
	if (!index) {
		index = new Map();
		for (const def of defs) {
			const list = index.get(def.label);
			if (list) list.push(def);
			else index.set(def.label, [def]);
		}
		byLabel.set(defs, index);
	}
	return index.get(label)?.find(accept);
}

export const imageDefsField = StateField.define<ImageDef[]>({
	create: (state) => scanDefinitions(state.doc),
	update: (defs, tr) => (tr.docChanged ? updateDefinitions(defs, tr.changes, tr.state.doc) : defs)
});
