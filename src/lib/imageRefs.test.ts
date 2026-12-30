import { describe, expect, test } from 'bun:test';
import { EditorState } from '@codemirror/state';
import type { ChangeSpec } from '@codemirror/state';
import {
	blobKey,
	dataUriToBlob,
	findDefinition,
	imageDefsField,
	imageRefLabel,
	normalizeLabel,
	scanDefinitions
} from './imageRefs';

const create = (doc: string) => EditorState.create({ doc, extensions: [imageDefsField] });

const urlOf = (state: EditorState, label: string) => {
	const def = findDefinition(state.field(imageDefsField), normalizeLabel(label));
	return def && state.sliceDoc(def.urlFrom, def.urlTo);
};

/** Aplica a mudança e confere o resultado incremental contra a varredura completa. */
const edit = (state: EditorState, changes: ChangeSpec) => {
	const next = state.update({ changes }).state;
	expect(next.field(imageDefsField)).toEqual(scanDefinitions(next.doc));
	return next;
};

describe('rótulos', () => {
	test('normaliza caixa e espaços', () => {
		expect(normalizeLabel('  Minha \t Imagem ')).toBe(normalizeLabel('minha imagem'));
	});

	test('usa o LinkLabel ou, se vazio ou ausente, o texto alternativo', () => {
		expect(imageRefLabel('alt', '[Image1]')).toBe('IMAGE1');
		expect(imageRefLabel('image1', '[]')).toBe('IMAGE1');
		expect(imageRefLabel('image1', null)).toBe('IMAGE1');
	});
});

describe('definições', () => {
	test('lê destino com e sem <>, com título e na linha seguinte', () => {
		const state = create('[a]: <x y.png>\n[b]: b.png "t"\n[c]:\n  c.png\n[d]: não é definição');
		expect(urlOf(state, 'A')).toBe('x y.png');
		expect(urlOf(state, 'b')).toBe('b.png');
		expect(urlOf(state, 'c')).toBe('c.png');
		expect(urlOf(state, 'd')).toBeUndefined();
	});

	test('a primeira vence e accept pode descartá-la', () => {
		const defs = create('[a]: 1.png\n[A]: 2.png').field(imageDefsField);
		expect(findDefinition(defs, 'A')?.from).toBe(0);
		expect(findDefinition(defs, 'A', (d) => d.from > 0)?.from).toBe(11);
	});

	test('acompanha as edições', () => {
		let state = create('texto\n\n[a]: 1.png\n[c]:\nc.png\n\nfim');
		state = edit(state, { from: 0, insert: 'mais\nlinhas\n' });
		expect(urlOf(state, 'a')).toBe('1.png');
		state = edit(state, { from: state.doc.length, insert: '\n[b]: 2.png' });
		expect(urlOf(state, 'b')).toBe('2.png');
		const at = state.doc.toString().indexOf('c.png');
		state = edit(state, { from: at, to: at + 1, insert: 'z' });
		expect(urlOf(state, 'c')).toBe('z.png');
		state = edit(state, { from: 0, to: state.doc.length, insert: 'nada' });
		expect(state.field(imageDefsField)).toEqual([]);
	});
});

describe('data URI', () => {
	test('a chave depende do comprimento e das amostras', () => {
		const key = (s: string) => blobKey(s.length, (a, b) => s.slice(a, b));
		const base = 'a'.repeat(600);
		expect(key(base)).toBe(key('a'.repeat(600)));
		expect(key(base)).not.toBe(key(base + 'a'));
		expect(key(base)).not.toBe(key(base.slice(0, -1) + 'b'));
		expect(key('abc')).toBe('3:abc:abc:abc');
	});

	test('decodifica base64 e texto', async () => {
		const png = dataUriToBlob('data:image/png;base64,aGVsbG8=');
		expect(png?.type).toBe('image/png');
		expect(await png?.text()).toBe('hello');
		expect(await dataUriToBlob('data:image/svg+xml,%3Csvg%2F%3E')?.text()).toBe('<svg/>');
	});

	test('rejeita URI inválida', () => {
		expect(dataUriToBlob('data:image/png;base64')).toBeNull();
		expect(dataUriToBlob('data:image/png;base64,@@@')).toBeNull();
		expect(dataUriToBlob('a.png')).toBeNull();
	});
});
