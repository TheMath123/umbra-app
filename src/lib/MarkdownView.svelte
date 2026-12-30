<script lang="ts">
	import { untrack } from 'svelte';
	import { convertFileSrc } from '@tauri-apps/api/core';
	import { openUrl } from '@tauri-apps/plugin-opener';
	import { writeText } from '@tauri-apps/plugin-clipboard-manager';
	import contentCopyIcon from '@material-design-icons/svg/outlined/content_copy.svg?raw';
	import checkIcon from '@material-design-icons/svg/outlined/check.svg?raw';
	import { EditorView, Decoration, WidgetType, keymap, BlockType, drawSelection } from '@codemirror/view';
	import type { DecorationSet } from '@codemirror/view';
	import { EditorState, StateField, StateEffect, Compartment, EditorSelection, CharCategory, RangeSet, Prec } from '@codemirror/state';
	import type { EditorState as EditorStateType, Extension, Line, Range, SelectionRange, Transaction } from '@codemirror/state';
	import { ViewPlugin } from '@codemirror/view';
	import type { ViewUpdate } from '@codemirror/view';
	import { markdown, markdownKeymap } from '@codemirror/lang-markdown';
	import { GFM } from '@lezer/markdown';
	import { syntaxTree, syntaxHighlighting } from '@codemirror/language';
	import type { SyntaxNode } from '@lezer/common';
	import {
		defaultKeymap,
		history,
		historyKeymap,
		indentWithTab,
		redo,
		cursorGroupForwardWin,
		selectGroupForwardWin,
		undoSelection,
		addCursorAbove,
		addCursorBelow,
		selectLine,
		simplifySelection
	} from '@codemirror/commands';
	import { selectNextOccurrence, selectSelectionMatches, highlightSelectionMatches } from '@codemirror/search';
	import { matchesShortcut } from './shortcuts.svelte';
	import type { CommandId } from './shortcuts.svelte';
	import { isExternalLink, resolveRelativePath } from './paths';
	import { FONT_STACKS, settings, effectiveFontFamily, effectiveFontSize, effectiveLineHeight, effectiveContentWidth } from './settings.svelte';
	import { isDarkThemeActive } from './themes.svelte';
	import { codeLanguages, highlightStyleFor } from './codeSyntax';
	import { loadTextLanguage } from './textLanguages';
	import { t, i18n } from './i18n.svelte';
	import {
		DATA_URI_CHIP_CHARS,
		LARGE_DOC_CHARS,
		MAX_WINDOW_CHARS,
		dataUriBytes,
		formatBytes,
		needsNewWindow,
		windowAround,
		windowAtCursor
	} from './previewWindow';
	import type { PreviewWindow } from './previewWindow';
	import { blobKey, dataUriToBlob, findDefinition, imageDefsField, imageRefLabel } from './imageRefs';
	import type { ImageDef } from './imageRefs';
	import type { DocStats } from './types';
	import { detectEol, applyEol } from './eol';
	import { renumberForTransaction } from './listRenumber';
	import type { Eol } from './eol';
	import Icon from './Icon.svelte';

	let {
		path,
		content,
		zoom = 100,
		active = true,
		mode = 'markdown',
		onSave,
		onNavigate,
		onStats
	}: {
		path: string;
		content: string;
		/** `text`: arquivo de texto comum — sem live preview/markdown, com realce
		 *  de sintaxe pela extensão e fonte monoespaçada. Fixo na criação. */
		mode?: 'markdown' | 'text';
		zoom?: number;
		/** Se essa aba é a visível no momento — a instância continua montada
		 *  (escondida) quando o usuário troca de aba, pra preservar scroll,
		 *  cursor e histórico de undo. Usado só pra reemitir as estatísticas
		 *  da barra de status ao voltar pra essa aba. */
		active?: boolean;
		onSave: (newContent: string) => Promise<void> | void;
		onNavigate?: (path: string) => void;
		onStats?: (stats: DocStats) => void;
	} = $props();

	let editorHost = $state<HTMLDivElement | null>(null);
	let bodyEl = $state<HTMLDivElement | null>(null);
	let view: EditorView | null = null;
	let saving = $state(false);

	/** A partir desse tamanho a aba avisa que o arquivo é grande. */
	const LARGE_FILE_WARN_BYTES = 5 * 1024 * 1024;

	/** Tamanho em bytes UTF-8, codificado em pedaços num buffer reaproveitado
	 *  (não duplica um texto de 100 MB na memória). Devolve 0 quando o texto nem
	 *  no pior caso (3 bytes por unidade) chega ao limite do aviso. */
	function largeFileBytes(text: string): number {
		if (text.length * 3 <= LARGE_FILE_WARN_BYTES) return 0;
		const CHUNK = 65_536;
		const encoder = new TextEncoder();
		const buffer = new Uint8Array(CHUNK * 3);
		let bytes = 0;
		for (let i = 0; i < text.length; i += CHUNK) {
			bytes += encoder.encodeInto(text.slice(i, i + CHUNK), buffer).written;
		}
		return bytes;
	}

	// Medido uma única vez, sobre o conteúdo com que a aba abriu.
	const fileBytes = untrack(() => largeFileBytes(content));
	let showLargeNotice = $state(fileBytes > LARGE_FILE_WARN_BYTES);

	/** Tamanho em MB com 1 casa, no idioma ativo. */
	function formatMegabytes(bytes: number): string {
		const format = new Intl.NumberFormat(i18n.locale, { minimumFractionDigits: 1, maximumFractionDigits: 1 });
		return `${format.format(bytes / (1024 * 1024))} MB`;
	}

	function dismissLargeNotice() {
		showLargeNotice = false;
		// o botão some do DOM: devolve o foco ao texto em vez de deixá-lo no body
		view?.focus();
	}

	function resolveImageSrc(basePath: string, src: string): string {
		if (isExternalLink(src) || src.startsWith('data:')) return src;
		return convertFileSrc(resolveRelativePath(basePath, src));
	}

	/** Blob URL por URI `data:` grande (ver blobKey). Sobrevive à hibernação,
	 *  porque o estado volta com as decorações; revogada em destroyEditor. */
	const blobUrls = new Map<string, string>();

	function revokeBlobUrls() {
		for (const url of blobUrls.values()) if (url.startsWith('blob:')) URL.revokeObjectURL(url);
		blobUrls.clear();
	}

	/** `src` do destino de imagem em [from, to). O base64 só é copiado do
	 *  documento quando ainda não está no cache. */
	function urlSrc(state: EditorStateType, basePath: string, from: number, to: number, key?: string): string {
		if (state.doc.sliceString(from, from + 1) === '<' && state.doc.sliceString(to - 1, to) === '>') {
			from++;
			to--;
		}
		if (to - from <= DATA_URI_CHIP_CHARS || !/^data:/i.test(state.doc.sliceString(from, from + 5))) {
			return resolveImageSrc(basePath, state.doc.sliceString(from, to));
		}
		key ??= blobKey(to - from, (a, b) => state.doc.sliceString(from + a, from + b));
		let url = blobUrls.get(key);
		if (url === undefined) {
			const uri = state.doc.sliceString(from, to);
			const blob = dataUriToBlob(uri);
			url = blob ? URL.createObjectURL(blob) : uri;
			blobUrls.set(key, url);
		}
		return url;
	}

	/** Descarta definições que a árvore, onde já chegou, mostra não serem uma
	 *  (ex.: dentro de bloco de código); além dela vale a leitura do texto. */
	function isDefinition(state: EditorStateType, def: ImageDef): boolean {
		const tree = syntaxTree(state);
		if (def.to >= tree.length && tree.length < state.doc.length) return true;
		for (let n: SyntaxNode | null = tree.resolveInner(def.urlFrom, 1); n; n = n.parent) {
			if (n.name === 'LinkReference') return true;
		}
		return false;
	}

	/** `src` e texto alternativo de um nó `Image`, inline ou por referência;
	 *  null quando não há destino. */
	function imageSource(node: SyntaxNode, state: EditorStateType, basePath: string) {
		const marks = node.getChildren('LinkMark');
		const alt = marks.length >= 2 ? state.doc.sliceString(marks[0].to, marks[1].from) : '';
		const url = node.getChild('URL');
		if (url) return { src: urlSrc(state, basePath, url.from, url.to), alt };
		if (marks.length !== 2) return null; // `![alt]()`
		const linkLabel = node.getChild('LinkLabel');
		const label = imageRefLabel(alt, linkLabel && state.doc.sliceString(linkLabel.from, linkLabel.to));
		const def = findDefinition(state.field(imageDefsField), label, (d) => isDefinition(state, d));
		return def ? { src: urlSrc(state, basePath, def.urlFrom, def.urlTo, def.key), alt } : null;
	}

	function followLink(basePath: string, href: string) {
		if (isExternalLink(href)) {
			openUrl(href).catch(() => {});
		} else if (!href.startsWith('#')) {
			onNavigate?.(resolveRelativePath(basePath, href));
		}
	}

	class ImageWidget extends WidgetType {
		src: string;
		alt: string;
		constructor(src: string, alt: string) {
			super();
			this.src = src;
			this.alt = alt;
		}
		eq(other: ImageWidget) {
			return other.src === this.src && other.alt === this.alt;
		}
		toDOM(view: EditorView) {
			// Wrapper com padding: margem no img vazaria pra fora do .cm-line e o
			// CodeMirror mede a altura sem ela.
			const wrap = document.createElement('span');
			wrap.className = 'cm-md-image-wrap';
			const img = document.createElement('img');
			img.decoding = 'async';
			img.loading = 'lazy';
			img.addEventListener('load', () => view.requestMeasure(), { once: true });
			img.src = this.src;
			img.alt = this.alt;
			img.className = 'cm-md-image';
			wrap.appendChild(img);
			return wrap;
		}
	}

	/** Substitui o texto de uma URI `data:` enorme: desenhar MBs de base64 numa
	 *  linha travaria o editor. O documento não muda. */
	class DataUriWidget extends WidgetType {
		label: string;
		constructor(label: string) {
			super();
			this.label = label;
		}
		eq(other: DataUriWidget) {
			return other.label === this.label;
		}
		toDOM() {
			const span = document.createElement('span');
			span.className = 'cm-md-data-chip';
			span.textContent = this.label;
			return span;
		}
		// o clique no chip posiciona o cursor ao lado dele, como em texto
		ignoreEvent() {
			return false;
		}
	}

	/** Átomo do chip: identifica a URI para o Ctrl+Backspace/Delete. */
	const dataAtomMark = Decoration.mark({});

	/** Intervalo e rótulo do chip para um nó `URL`, ou null se não for uma URI
	 *  `data:` grande. Lê só o começo do texto, nunca a URI inteira. */
	function dataUriChip(state: EditorStateType, from: number, to: number) {
		if (to - from <= DATA_URI_CHIP_CHARS) return null;
		// referências usam a forma <data:...>: os "<>" continuam visíveis
		if (state.doc.sliceString(from, from + 1) === '<') {
			from++;
			to--;
		}
		if (to - from <= DATA_URI_CHIP_CHARS) return null;
		const head = state.doc.sliceString(from, from + 256);
		if (!/^data:/i.test(head)) return null;
		const size = formatBytes(dataUriBytes(head, to - from), i18n.locale);
		const key = /^data:image\//i.test(head) ? 'editor.embeddedImage' : 'editor.embeddedData';
		return { from, to, label: t(key, { size }) };
	}

	/** Marcador de lista com bolinha: o glifo muda conforme o nível de
	 *  aninhamento (disco, círculo vazio, quadrado — ciclo de 3). */
	const BULLET_GLYPHS = ['•', '◦', '▪'];

	class BulletWidget extends WidgetType {
		glyph: string;
		constructor(glyph: string) {
			super();
			this.glyph = glyph;
		}
		eq(other: BulletWidget) {
			return other.glyph === this.glyph;
		}
		toDOM() {
			const span = document.createElement('span');
			span.className = 'cm-md-bullet';
			span.textContent = this.glyph;
			return span;
		}
	}

	/** Marcador de lista ordenada aninhada (a., i.): só decoração do preview,
	 *  o "1." continua no texto do documento. */
	class OrderedMarkWidget extends WidgetType {
		label: string;
		constructor(label: string) {
			super();
			this.label = label;
		}
		eq(other: OrderedMarkWidget) {
			return other.label === this.label;
		}
		toDOM() {
			const span = document.createElement('span');
			span.className = 'cm-md-list-mark';
			span.textContent = this.label;
			return span;
		}
	}

	/** Nível de aninhamento do ListItem (0 = lista de topo), contado pelos
	 *  BulletList/OrderedList ancestrais na árvore sintática. */
	function listLevel(item: SyntaxNode): number {
		let depth = 0;
		for (let p = item.parent; p; p = p.parent) {
			if (p.name === 'BulletList' || p.name === 'OrderedList') depth++;
		}
		return Math.max(0, depth - 1);
	}

	function toLetters(n: number): string {
		let s = '';
		while (n > 0) {
			n--;
			s = String.fromCharCode(97 + (n % 26)) + s;
			n = Math.floor(n / 26);
		}
		return s;
	}

	function toRoman(n: number): string {
		if (n < 1 || n >= 4000) return String(n);
		const table: [number, string][] = [
			[1000, 'm'], [900, 'cm'], [500, 'd'], [400, 'cd'], [100, 'c'], [90, 'xc'],
			[50, 'l'], [40, 'xl'], [10, 'x'], [9, 'ix'], [5, 'v'], [4, 'iv'], [1, 'i']
		];
		let s = '';
		for (const [v, r] of table) {
			while (n >= v) {
				s += r;
				n -= v;
			}
		}
		return s;
	}

	/** Número efetivo do item numa lista ordenada: o número do primeiro item
	 *  mais a posição entre os irmãos (o markdown ignora os números digitados
	 *  nos itens seguintes). */
	function orderedNumber(item: SyntaxNode, state: EditorStateType): number {
		const first = item.parent?.getChild('ListItem')?.getChild('ListMark');
		const start = first ? parseInt(state.doc.sliceString(first.from, first.to), 10) : NaN;
		let index = 0;
		for (let s = item.prevSibling; s; s = s.prevSibling) if (s.name === 'ListItem') index++;
		return (Number.isFinite(start) ? start : 1) + index;
	}

	class HrWidget extends WidgetType {
		eq() {
			return true;
		}
		get estimatedHeight() {
			return Math.round(effectiveFontSize() * 3) + 1;
		}
		toDOM() {
			const wrap = document.createElement('div');
			wrap.className = 'cm-md-hr-wrap';
			const hr = document.createElement('hr');
			hr.className = 'cm-md-hr';
			wrap.appendChild(hr);
			return wrap;
		}
	}

	/** Cerca (```) escondida fora da edição: bloco sem altura, só pra
	 *  substituir a linha inteira. */
	class FenceHiddenWidget extends WidgetType {
		eq() {
			return true;
		}
		get estimatedHeight() {
			return 0;
		}
		toDOM() {
			const div = document.createElement('div');
			div.className = 'cm-md-fence-hidden';
			return div;
		}
	}

	async function copyText(text: string): Promise<boolean> {
		try {
			await writeText(text);
			return true;
		} catch {
			try {
				await navigator.clipboard.writeText(text);
				return true;
			} catch {
				return false;
			}
		}
	}

	/** Botão "copiar" do bloco de código. Fica num wrapper de altura zero
	 *  colado no topo do bloco (o botão é posicionado em absoluto), então
	 *  não mexe na medição de altura do CodeMirror. ignoreEvent no padrão
	 *  (true): o clique é tratado aqui, no próprio DOM. */
	class CopyCodeWidget extends WidgetType {
		text: string;
		constructor(text: string) {
			super();
			this.text = text;
		}
		eq(other: CopyCodeWidget) {
			return other.text === this.text;
		}
		get estimatedHeight() {
			return 0;
		}
		toDOM() {
			const wrap = document.createElement('div');
			wrap.className = 'cm-md-code-btn-wrap';
			const btn = document.createElement('button');
			btn.type = 'button';
			btn.className = 'cm-md-code-btn';
			const icon = document.createElement('span');
			icon.className = 'cm-md-code-btn-icon';
			const setState = (done: boolean) => {
				const label = t(done ? 'editor.copied' : 'editor.copyCode');
				btn.setAttribute('aria-label', label);
				btn.title = label;
				icon.innerHTML = done ? checkIcon : contentCopyIcon;
			};
			setState(false);
			btn.appendChild(icon);
			// não rouba o foco nem a seleção do editor
			btn.addEventListener('mousedown', (e) => e.preventDefault());
			let timer: ReturnType<typeof setTimeout> | undefined;
			btn.addEventListener('click', async (e) => {
				e.preventDefault();
				if (!(await copyText(this.text))) return;
				setState(true);
				clearTimeout(timer);
				timer = setTimeout(() => setState(false), 1000);
			});
			wrap.appendChild(btn);
			return wrap;
		}
	}

	/** Wrapper do botão "copiar" do bloco sob o ponteiro. O botão fica antes
	 *  das linhas do bloco, então sobe pelos irmãos anteriores até achá-lo. */
	function codeBlockWrap(el: Element | null): HTMLElement | null {
		let s = (el?.closest('.cm-md-code-line, .cm-md-code-btn-wrap, .cm-md-fence-hidden') ?? null) as HTMLElement | null;
		for (; s; s = s.previousElementSibling as HTMLElement | null) {
			if (s.classList.contains('cm-md-code-btn-wrap')) return s;
			if (!s.classList.contains('cm-md-code-line') && !s.classList.contains('cm-md-fence-hidden')) return null;
		}
		return null;
	}

	let hoveredCodeWrap: HTMLElement | null = null;
	function setHoveredCodeWrap(wrap: HTMLElement | null) {
		if (wrap === hoveredCodeWrap) return;
		hoveredCodeWrap?.classList.remove('cm-md-code-hover');
		wrap?.classList.add('cm-md-code-hover');
		hoveredCodeWrap = wrap;
	}

	// ignoreEvent fica no padrão (true): o CodeMirror não vê eventos de dentro
	// da tabela e o clique é tratado no próprio DOM (onTableMouseDown).
	class TableWidget extends WidgetType {
		rows: string[][];
		headerRowCount: number;
		aligns: (string | null)[];
		inQuote: boolean;
		basePath: string;
		key: string;
		constructor(rows: string[][], headerRowCount: number, aligns: (string | null)[], inQuote: boolean, basePath: string) {
			super();
			this.rows = rows;
			this.headerRowCount = headerRowCount;
			this.aligns = aligns;
			this.inQuote = inQuote;
			this.basePath = basePath;
			this.key = JSON.stringify([rows, headerRowCount, aligns, inQuote]);
		}
		eq(other: TableWidget) {
			return other.key === this.key;
		}
		get estimatedHeight() {
			const fs = effectiveFontSize();
			return Math.round(this.rows.length * (fs * 0.95 * effectiveLineHeight() + 13) + 1 + fs * 1.5);
		}
		toDOM(view: EditorView) {
			const wrap = document.createElement('div');
			wrap.className = this.inQuote ? 'cm-md-table-wrap cm-md-table-in-quote' : 'cm-md-table-wrap';
			const table = document.createElement('table');
			table.className = 'cm-md-table';
			this.rows.forEach((cells, i) => {
				const tr = document.createElement('tr');
				cells.forEach((html, j) => {
					const cell = document.createElement(i < this.headerRowCount ? 'th' : 'td');
					cell.innerHTML = html;
					cell.dataset.row = String(i);
					cell.dataset.col = String(j);
					if (this.aligns[j]) cell.style.textAlign = this.aligns[j]!;
					tr.appendChild(cell);
				});
				table.appendChild(tr);
			});
			wrap.appendChild(table);
			for (const img of table.querySelectorAll('img')) {
				const m = () => view.requestMeasure();
				img.addEventListener('load', m, { once: true });
				img.addEventListener('error', m, { once: true });
			}
			wrap.addEventListener('mousedown', (e) => onTableMouseDown(e, view, wrap, this.basePath));
			return wrap;
		}
	}

	/** Clique na tabela: link navega; o resto entra em edição com o caret no
	 *  fim da célula clicada. A posição sai da árvore na hora do clique —
	 *  o DOM pode ter sido reaproveitado (eq) depois de edições acima. */
	function onTableMouseDown(e: MouseEvent, v: EditorView, wrap: HTMLElement, basePath: string) {
		if (e.button !== 0) return;
		const el = e.target as Element;
		if (el === wrap && e.offsetY >= wrap.clientHeight) return; // scrollbar horizontal do wrapper
		const link = el.closest('.cm-md-link[data-href]');
		if (link && !(e.ctrlKey || e.metaKey)) {
			const href = link.getAttribute('data-href')!;
			if (href && !href.startsWith('#')) {
				e.preventDefault();
				followLink(basePath, href);
				return;
			}
		}
		e.preventDefault();
		const start = v.posAtDOM(wrap);
		// fim da primeira linha: o widget pode começar antes de Table.from (tabela em citação)
		let n: SyntaxNode | null = syntaxTree(v.state).resolveInner(v.state.doc.lineAt(start).to, -1);
		while (n && n.name !== 'Table') n = n.parent;
		if (!n) return;
		let pos = n.from;
		const cellEl = el.closest('th,td') as HTMLElement | null;
		if (cellEl) {
			const rows = [...n.getChildren('TableHeader'), ...n.getChildren('TableRow')];
			const row = rows[Number(cellEl.dataset.row)];
			if (row) {
				const s = rowSlots(row)[Number(cellEl.dataset.col)];
				pos = s ? (s.cell ? s.cell.to : Math.min(s.from + 1, s.to)) : row.to;
			}
		}
		v.focus();
		v.dispatch({ selection: { anchor: pos }, userEvent: 'select' });
	}

	function overlaps(state: EditorStateType, from: number, to: number): boolean {
		return state.selection.ranges.some((r) => r.from <= to && r.to >= from);
	}

	function escapeHtml(s: string): string {
		return s.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;');
	}
	const escapeAttr = (s: string) => escapeHtml(s).replace(/"/g, '&quot;').replace(/'/g, '&#39;');

	/** Renderiza o conteúdo inline (negrito, itálico, código, riscado, link,
	 *  imagem) para HTML simples — usado dentro de células de tabela, que o
	 *  CodeMirror não decora token a token como o resto do documento (a
	 *  tabela vira um widget substituindo o node inteiro). */
	function renderRange(parent: SyntaxNode, from: number, to: number, state: EditorStateType, basePath: string): string {
		let html = '';
		let pos = from;
		for (let n = parent.firstChild; n; n = n.nextSibling) {
			if (n.to <= from || n.from >= to) continue;
			if (n.from > pos) html += escapeHtml(state.doc.sliceString(pos, n.from));
			html += renderInlineNode(n, state, basePath);
			pos = n.to;
		}
		if (pos < to) html += escapeHtml(state.doc.sliceString(pos, to));
		return html;
	}

	function renderInlineHtml(c: SyntaxNode, state: EditorStateType, basePath: string): string {
		return renderRange(c, c.from, c.to, state, basePath);
	}

	function renderInlineNode(node: SyntaxNode, state: EditorStateType, basePath: string): string {
		const slice = (a: number, b: number) => state.doc.sliceString(a, b);
		const inner = (markName: string) => {
			const marks = node.getChildren(markName);
			return { from: marks[0]?.to ?? node.from, to: marks[1]?.from ?? node.to };
		};
		const wrapTag = (tag: string, mark: string) => {
			const { from, to } = inner(mark);
			return `<${tag}>${renderRange(node, from, to, state, basePath)}</${tag}>`;
		};
		switch (node.name) {
			case 'StrongEmphasis':
				return wrapTag('strong', 'EmphasisMark');
			case 'Emphasis':
				return wrapTag('em', 'EmphasisMark');
			case 'Strikethrough':
				return wrapTag('s', 'StrikethroughMark');
			case 'InlineCode': {
				const { from, to } = inner('CodeMark');
				// o lezer não gera Escape dentro de InlineCode
				return `<code>${escapeHtml(slice(from, to).replace(/\\\|/g, '|'))}</code>`;
			}
			case 'Link': {
				const { from, to } = inner('LinkMark');
				const url = node.getChild('URL');
				const href = url ? slice(url.from, url.to) : '';
				return `<span class="cm-md-link cm-md-link-live" data-href="${escapeAttr(href)}">${renderRange(node, from, to, state, basePath)}</span>`;
			}
			case 'Image': {
				const image = imageSource(node, state, basePath);
				if (!image) return escapeHtml(slice(node.from, node.to));
				return `<img class="cm-md-cell-image" decoding="async" loading="lazy" src="${escapeAttr(image.src)}" alt="${escapeAttr(image.alt)}">`;
			}
			case 'Escape':
				return escapeHtml(slice(node.from + 1, node.to));
			case 'Entity':
				return slice(node.from, node.to); // o regex do lezer só aceita entidades válidas
			default:
				return escapeHtml(slice(node.from, node.to));
		}
	}

	type CellSlot = { from: number; to: number; cell: SyntaxNode | null };

	/** Mesma contagem do parseRow do lezer: pipe inicial/final opcionais,
	 *  célula vazia (sem TableCell) mantém o slot. */
	function rowSlots(row: SyntaxNode): CellSlot[] {
		const slots: CellSlot[] = [];
		let start = row.from;
		let cell: SyntaxNode | null = null;
		let sawDelim = false;
		for (let c = row.firstChild; c; c = c.nextSibling) {
			if (c.name === 'TableCell') cell = c;
			else if (c.name === 'TableDelimiter') {
				if (sawDelim || cell) slots.push({ from: start, to: c.from, cell });
				start = c.to;
				cell = null;
				sawDelim = true;
			}
		}
		if (cell) slots.push({ from: start, to: row.to, cell });
		return slots;
	}

	function cellsOf(row: SyntaxNode, state: EditorStateType, cols: number, basePath: string): string[] {
		const out = rowSlots(row)
			.slice(0, cols)
			.map((s) => (s.cell ? renderInlineHtml(s.cell, state, basePath) : ''));
		while (out.length < cols) out.push('');
		return out;
	}

	function tableAligns(table: SyntaxNode, state: EditorStateType, cols: number): (string | null)[] {
		const d = table.getChild('TableDelimiter'); // linha |---|:-:| (filho direto de Table)
		const parts = d
			? state.doc.sliceString(d.from, d.to).trim().replace(/^\|/, '').replace(/\|$/, '').split('|')
			: [];
		const out = parts.slice(0, cols).map((p) => {
			const s = p.trim();
			const l = s.startsWith(':');
			const r = s.endsWith(':');
			return l && r ? 'center' : r ? 'right' : l ? 'left' : null;
		});
		while (out.length < cols) out.push(null);
		return out;
	}

	/** `window` é o trecho decorado (o documento todo abaixo de LARGE_DOC_CHARS). */
	type Preview = { deco: DecorationSet; atoms: RangeSet<Decoration>; window: PreviewWindow };
	const refreshPreview = StateEffect.define<null>();
	const setPreviewWindow = StateEffect.define<PreviewWindow>();
	const atomMark = Decoration.mark({});
	const POINTER_SETTLE_MS = 500; // >= tempo padrão de duplo clique do Windows
	let pointerSelecting = false;
	let refreshTimer: ReturnType<typeof setTimeout> | undefined;
	let releasePointer: (() => void) | null = null;

	/** Durante um gesto de mouse o preview fica congelado: revelar os
	 *  marcadores no mousedown deslocaria o texto sob o ponteiro (o mouseup
	 *  ou o duplo clique cairiam em outro caractere). */
	function armPointerFreeze(v: EditorView) {
		pointerSelecting = true;
		clearTimeout(refreshTimer);
		releasePointer?.();
		const doc = v.dom.ownerDocument;
		const win = doc.defaultView!;
		const end = () => {
			releasePointer?.();
			refreshTimer = setTimeout(() => {
				pointerSelecting = false;
				if (view === v) v.dispatch({ effects: refreshPreview.of(null) });
			}, POINTER_SETTLE_MS);
		};
		const onMove = (e: MouseEvent) => {
			if (e.buttons === 0) end();
		};
		doc.addEventListener('mouseup', end, true);
		doc.addEventListener('mousemove', onMove, true);
		win.addEventListener('blur', end);
		releasePointer = () => {
			doc.removeEventListener('mouseup', end, true);
			doc.removeEventListener('mousemove', onMove, true);
			win.removeEventListener('blur', end);
			releasePointer = null;
		};
	}

	/**
	 * O coração da edição "estilo Typora": para cada elemento de sintaxe,
	 * quando o cursor não está nele, os marcadores (**, #, `, [](...) )
	 * somem e só sobra o texto já estilizado; quando o cursor entra, os
	 * marcadores reaparecem (discretos) para poder editar em texto puro.
	 */
	function buildLivePreview(state: EditorStateType, basePath: string, win: PreviewWindow): Preview {
		if (state.doc.length <= LARGE_DOC_CHARS) win = { from: 0, to: state.doc.length };
		// Blocos que cruzam a borda da janela (citação/código gigantes) decoram
		// só as linhas de dentro dela.
		const winFirst = state.doc.lineAt(win.from).number;
		const winLast = state.doc.lineAt(win.to).number;
		const ranges: { from: number; to: number; deco: Decoration }[] = [];
		const atoms: Range<Decoration>[] = [];
		const push = (from: number, to: number, deco: Decoration) => ranges.push({ from, to, deco });
		const hide = (from: number, to: number, block = false) => {
			if (to > from) push(from, to, Decoration.replace(block ? { block: true } : {}));
		};
		const markDiscreet = (from: number, to: number) => {
			if (to > from) push(from, to, Decoration.mark({ class: 'cm-md-mark' }));
		};

		syntaxTree(state).iterate({
			from: win.from,
			to: win.to,
			enter(node) {
				switch (node.name) {
					case 'URL': {
						// Imagem fora de edição vira widget e link fora de edição
						// esconde a URL; nos demais casos o texto apareceria cru.
						const parent = node.node.parent;
						const hidden =
							(parent?.name === 'Image' || parent?.name === 'Link') && !overlaps(state, parent.from, parent.to);
						if (hidden) break;
						const chip = dataUriChip(state, node.from, node.to);
						if (chip) {
							push(chip.from, chip.to, Decoration.replace({ widget: new DataUriWidget(chip.label) }));
							atoms.push(dataAtomMark.range(chip.from, chip.to));
						}
						break;
					}
					case 'ATXHeading1':
					case 'ATXHeading2':
					case 'ATXHeading3':
					case 'ATXHeading4':
					case 'ATXHeading5':
					case 'ATXHeading6': {
						const level = node.name.slice(-1);
						const line = state.doc.lineAt(node.from);
						push(line.from, line.from, Decoration.line({ class: `cm-heading cm-heading-${level}` }));
						// Revela o "# " só com o cursor no próprio prefixo: revelar com o
						// cursor em qualquer ponto da linha deslocaria o texto no clique.
						const mark = node.node.getChild('HeaderMark');
						if (mark) {
							let end = mark.to;
							if (state.doc.sliceString(end, end + 1) === ' ') end += 1;
							if (overlaps(state, line.from, end)) markDiscreet(mark.from, end);
							else hide(mark.from, end);
						}
						break;
					}
					case 'StrongEmphasis':
					case 'Emphasis':
					case 'Strikethrough': {
						const focused = overlaps(state, node.from, node.to);
						const cls =
							node.name === 'StrongEmphasis'
								? 'cm-md-strong'
								: node.name === 'Emphasis'
									? 'cm-md-em'
									: 'cm-md-strike';
						push(node.from, node.to, Decoration.mark({ class: cls }));
						const markName = node.name === 'Strikethrough' ? 'StrikethroughMark' : 'EmphasisMark';
						for (const m of node.node.getChildren(markName)) {
							if (focused) markDiscreet(m.from, m.to);
							else hide(m.from, m.to);
						}
						break;
					}
					case 'InlineCode': {
						const focused = overlaps(state, node.from, node.to);
						push(node.from, node.to, Decoration.mark({ class: 'cm-md-code' }));
						for (const m of node.node.getChildren('CodeMark')) {
							if (focused) markDiscreet(m.from, m.to);
							else hide(m.from, m.to);
						}
						break;
					}
					case 'Link': {
						const focused = overlaps(state, node.from, node.to);
						const marks = node.node.getChildren('LinkMark');
						push(node.from, node.to, Decoration.mark({ class: focused ? 'cm-md-link' : 'cm-md-link cm-md-link-live' }));
						if (marks.length >= 2) {
							if (focused) {
								markDiscreet(marks[0].from, marks[0].to);
								markDiscreet(marks[1].from, node.to);
							} else {
								hide(marks[0].from, marks[0].to);
								hide(marks[1].from, node.to);
							}
						}
						break;
					}
					case 'Image': {
						const focused = overlaps(state, node.from, node.to);
						if (!focused) {
							// sem definição para a referência, fica o texto
							const image = imageSource(node.node, state, basePath);
							if (image) {
								push(node.from, node.to, Decoration.replace({ widget: new ImageWidget(image.src, image.alt) }));
							}
						}
						break;
					}
					case 'ListItem': {
						const isOrdered = node.node.parent?.name === 'OrderedList';
						const mark = node.node.getChild('ListMark');
						if (mark) {
							const level = listLevel(node.node) % 3;
							if (isOrdered) {
								const markLine = state.doc.lineAt(mark.from);
								// Níveis 2 e 3 viram letra/romano só fora da linha em edição;
								// com o cursor na linha o "1." cru reaparece.
								if (level > 0 && !overlaps(state, markLine.from, markLine.to)) {
									const n = orderedNumber(node.node, state);
									const delim = state.doc.sliceString(mark.to - 1, mark.to);
									const label = (level === 1 ? toLetters(n) : toRoman(n)) || String(n);
									push(mark.from, mark.to, Decoration.replace({ widget: new OrderedMarkWidget(label + delim) }));
								} else push(mark.from, mark.to, Decoration.mark({ class: 'cm-md-list-mark' }));
							} else {
								push(mark.from, mark.to, Decoration.replace({ widget: new BulletWidget(BULLET_GLYPHS[level]) }));
								// bullet + espaço como átomo: o caret não para entre os dois
								const end = state.doc.sliceString(mark.to, mark.to + 1) === ' ' ? mark.to + 1 : mark.to;
								if (end > mark.from + 1) atoms.push(atomMark.range(mark.from, end));
							}
						}
						break;
					}
					case 'TaskMarker': {
						const checked = state.doc.sliceString(node.from, node.to).includes('x');
						push(
							node.from,
							node.to,
							Decoration.mark({ class: checked ? 'cm-md-task cm-md-task-done' : 'cm-md-task' })
						);
						break;
					}
					case 'Blockquote': {
						// Sem padding/margem na linha (mexem na métrica que o CodeMirror
						// usa pra mapear clique/Home/End em linha com quebra visual): a
						// barra é um `::before` fora da coluna de texto. O "> " some
						// (replace inline, mesmo padrão dos "# " dos títulos) nas linhas
						// sem cursor; na linha com cursor/seleção aparece cru e discreto.
						let depth = 0;
						for (let p: SyntaxNode | null = node.node; p; p = p.parent) if (p.name === 'Blockquote') depth++;
						const cls = `cm-md-quote-line cm-md-quote-d${Math.min(depth, 3)}`;
						const first = Math.max(winFirst, state.doc.lineAt(node.from).number);
						const last = Math.min(winLast, state.doc.lineAt(node.to).number);
						for (let n = first; n <= last; n++) {
							const l = state.doc.line(n);
							push(l.from, l.from, Decoration.line({ class: cls }));
						}
						for (const m of node.node.getChildren('QuoteMark')) {
							if (m.to < win.from || m.from > win.to) continue;
							const l = state.doc.lineAt(m.from);
							let end = m.to;
							if (state.doc.sliceString(end, end + 1) === ' ') end += 1;
							if (overlaps(state, l.from, l.to)) markDiscreet(m.from, m.to);
							else hide(m.from, end);
						}
						break;
					}
					case 'HorizontalRule': {
						if (!overlaps(state, node.from, node.to)) {
							push(node.from, node.to, Decoration.replace({ widget: new HrWidget(), block: true }));
						}
						break;
					}
					case 'FencedCode': {
						const firstLine = state.doc.lineAt(node.from);
						const lastLine = state.doc.lineAt(node.to);
						// As linhas não têm padding — isso mexe na métrica que o
						// CodeMirror usa pra mapear clique/Home/End em linha com quebra
						// visual. Só o fundo marca a caixa.
						const marks = node.node.getChildren('CodeMark');
						const hasClose = marks.length >= 2 && state.doc.lineAt(marks[marks.length - 1].from).number > firstLine.number;
						const lastContent = hasClose ? lastLine.number - 1 : lastLine.number;
						// Cercas só somem com o cursor fora do bloco, com conteúdo entre
						// elas (bloco vazio ficaria sem altura e sem como editar) e sem
						// prefixo de citação/lista na linha (> , - ) — esses ficam visíveis.
						const bare = (l: Line, markFrom: number) => /^\s*$/.test(state.doc.sliceString(l.from, markFrom));
						const away = !overlaps(state, node.from, node.to);
						const hasContent = lastContent > firstLine.number;
						const hideOpen = away && hasContent && marks.length > 0 && bare(firstLine, marks[0].from);
						const hideClose = away && hasContent && hasClose && bare(lastLine, marks[marks.length - 1].from);
						if (hideOpen) push(firstLine.from, firstLine.to, Decoration.replace({ widget: new FenceHiddenWidget(), block: true }));
						if (hideClose) push(lastLine.from, lastLine.to, Decoration.replace({ widget: new FenceHiddenWidget(), block: true }));
						const firstVis = hideOpen ? firstLine.number + 1 : firstLine.number;
						const lastVis = hideClose ? lastLine.number - 1 : lastLine.number;
						for (let n = Math.max(firstVis, winFirst); n <= Math.min(lastVis, winLast); n++) {
							push(state.doc.line(n).from, state.doc.line(n).from, Decoration.line({ class: 'cm-md-code-line' }));
						}
						push(state.doc.line(firstVis).from, state.doc.line(firstVis).from, Decoration.line({ class: 'cm-md-code-first' }));
						push(state.doc.line(lastVis).from, state.doc.line(lastVis).from, Decoration.line({ class: 'cm-md-code-last' }));
						// Botão acima da janela não aparece: não vale copiar o bloco inteiro.
						if (firstLine.to < win.from) break;
						// Conteúdo do bloco (sem cercas nem info-string): os CodeText
						// já trazem as quebras de linha entre si.
						const code = node.node
							.getChildren('CodeText')
							.map((c) => state.doc.sliceString(c.from, c.to))
							.join('')
							.replace(/\n+$/, '');
						push(firstLine.from, firstLine.from, Decoration.widget({ widget: new CopyCodeWidget(code), block: true, side: -1 }));
						break;
					}
					case 'Table': {
						const fromLine = state.doc.lineAt(node.from);
						const toLine = state.doc.lineAt(node.to);
						const prefix = state.doc.sliceString(fromLine.from, node.from);
						// Tabela em citação: o widget cobre as linhas inteiras (inclusive o
						// "> "). Com marcador de lista no prefixo, mantém node.from pra
						// não esconder o bullet.
						const fullLine = /^[\s>]*$/.test(prefix);
						const from = fullLine ? fromLine.from : node.from;
						const to = fullLine ? toLine.to : node.to;
						if (!overlaps(state, from, to)) {
							const header = node.node.getChild('TableHeader');
							const cols = header ? rowSlots(header).length : 0;
							if (cols > 0) {
								const rows: string[][] = [];
								let headerRowCount = 0;
								for (const h of node.node.getChildren('TableHeader')) {
									rows.push(cellsOf(h, state, cols, basePath));
									headerRowCount++;
								}
								for (const r of node.node.getChildren('TableRow')) {
									rows.push(cellsOf(r, state, cols, basePath));
								}
								push(
									from,
									to,
									Decoration.replace({
										widget: new TableWidget(
											rows,
											headerRowCount,
											tableAligns(node.node, state, cols),
											prefix.includes('>'),
											basePath
										),
										block: true
									})
								);
							}
						}
						break;
					}
				}
			}
		});

		return {
			deco: Decoration.set(
				ranges.map((r) => r.deco.range(r.from, r.to)),
				true
			),
			atoms: RangeSet.of(atoms, true),
			window: win
		};
	}

	/** Janela atual levada para o documento novo; refeita em torno do cursor se
	 *  o documento acabou de ficar grande ou se ela inchou (colagem enorme). */
	function nextWindow(value: Preview, tr: Transaction): PreviewWindow {
		for (const e of tr.effects) if (e.is(setPreviewWindow)) return e.value;
		if (!tr.docChanged) return value.window;
		const { doc, selection } = tr.state;
		const from = doc.lineAt(tr.changes.mapPos(value.window.from, -1)).from;
		const to = doc.lineAt(tr.changes.mapPos(value.window.to, 1)).to;
		const outgrown = tr.startState.doc.length <= LARGE_DOC_CHARS || to - from > MAX_WINDOW_CHARS;
		return outgrown ? windowAtCursor(doc, selection.main.head) : { from, to };
	}

	/** Move a janela do preview quando o viewport chega à borda dela. O dispatch
	 *  fica para o próximo quadro: dentro de `update` o CodeMirror não aceita. */
	const previewWindowPlugin = (field: StateField<Preview>) =>
		ViewPlugin.fromClass(
			class {
				raf = 0;
				view: EditorView;
				constructor(v: EditorView) {
					this.view = v;
					this.check();
				}
				update(_: ViewUpdate) {
					this.check();
				}
				stale() {
					const v = this.view;
					const length = v.state.doc.length;
					return length > LARGE_DOC_CHARS && needsNewWindow(v.state.field(field).window, v.viewport, length);
				}
				check() {
					// durante um gesto de mouse o preview fica congelado; o
					// refreshPreview do fim do gesto passa por aqui de novo
					if (this.raf || pointerSelecting || !this.stale()) return;
					this.raf = requestAnimationFrame(() => {
						this.raf = 0;
						const v = this.view;
						if (view !== v || pointerSelecting || !this.stale()) return;
						v.dispatch({ effects: setPreviewWindow.of(windowAround(v.state.doc, v.viewport)) });
					});
				}
				destroy() {
					cancelAnimationFrame(this.raf);
				}
			}
		);

	/**
	 * Precisa ser um StateField, não um ViewPlugin: decorações de bloco
	 * (as da tabela e do bloco de código cercado) só são aceitas quando
	 * vêm de um StateField — um ViewPlugin lança "Block decorations may
	 * not be specified via plugins".
	 */
	function livePreviewField(basePath: string) {
		const field: StateField<Preview> = StateField.define<Preview>({
			create(state) {
				return buildLivePreview(state, basePath, windowAtCursor(state.doc, state.selection.main.head));
			},
			update(value, tr) {
				// O parser de markdown roda em segundo plano para documentos
				// maiores: a árvore sintática pode continuar incompleta bem
				// depois do `create()`, e vai terminando em transações que não
				// mudam o texto nem a seleção. Sem essa comparação, blocos mais
				// abaixo no arquivo (tabelas, links, "---"...) só ganhavam
				// formatação quando algo mais disparava um recálculo (como
				// clicar e mover o cursor).
				const treeChanged = syntaxTree(tr.startState) !== syntaxTree(tr.state);
				const forced = tr.effects.some((e) => e.is(refreshPreview) || e.is(setPreviewWindow));
				const frozen =
					pointerSelecting && !tr.docChanged && !treeChanged && !forced && tr.isUserEvent('select.pointer');
				const win = nextWindow(value, tr);
				if (!frozen && (tr.docChanged || tr.selection || treeChanged || forced)) {
					return buildLivePreview(tr.state, basePath, win);
				}
				return { deco: value.deco.map(tr.changes), atoms: value.atoms.map(tr.changes), window: win };
			},
			provide: (field) => [
				EditorView.decorations.from(field, (v) => v.deco),
				EditorView.atomicRanges.of((v) => v.state.field(field).atoms)
			]
		});
		return [imageDefsField, field, previewWindowPlugin(field)];
	}

	function linkNodeAt(editorView: EditorView, pos: number): SyntaxNode | null {
		let node: SyntaxNode | null = syntaxTree(editorView.state).resolveInner(pos, 1);
		while (node) {
			if (node.name === 'Link' || node.name === 'Image' || node.name === 'URL') return node;
			node = node.parent;
		}
		return null;
	}

	/** Clique simples num link navega — como um link de verdade.
	 *  Ctrl/Cmd+clique, ou link já em edição, só posiciona o cursor. */
	function linkClickHandler(basePath: string) {
		return (e: MouseEvent, editorView: EditorView) => {
			if (e.button !== 0 || e.ctrlKey || e.metaKey || e.shiftKey || e.altKey || e.detail > 1) return false;
			const target = e.target instanceof Element ? e.target.closest('.cm-md-link') : null;
			if (!target) return false;
			const node = linkNodeAt(editorView, editorView.posAtDOM(target, 0));
			if (!node) return false;
			let outer: SyntaxNode | null = node;
			while (outer && outer.name !== 'Link' && outer.name !== 'Image') outer = outer.parent;
			const range = outer ?? node;
			if (overlaps(editorView.state, range.from, range.to)) return false; // link em edição: o CM posiciona o caret
			const urlNode = node.name === 'URL' ? node : node.getChild('URL');
			if (!urlNode) return false;
			const href = editorView.state.doc.sliceString(urlNode.from, urlNode.to);
			if (href.startsWith('#')) return false;
			e.preventDefault();
			followLink(basePath, href);
			return true;
		};
	}

	/** Enquanto Ctrl/Cmd está pressionado, o cursor vira "texto" sobre um
	 *  link/imagem (sinal de "clique aqui para editar" em vez de navegar). */
	function onWindowKeydown(e: KeyboardEvent) {
		if (e.key === 'Control' || e.key === 'Meta') editorHost?.classList.add('modifier-down');
	}
	function onWindowKeyup(e: KeyboardEvent) {
		if (e.key === 'Control' || e.key === 'Meta') editorHost?.classList.remove('modifier-down');
	}
	function onWindowBlur() {
		editorHost?.classList.remove('modifier-down');
	}

	/** PageUp/PageDown rolando o `.body` (o scroller real; o padrão do CodeMirror
	 *  mede o .cm-scroller, que aqui tem a altura do documento) exatamente uma
	 *  página e pondo o caret no que ficou na mesma altura da tela. Rolar
	 *  primeiro evita que uma tabela/hr no caminho faça a página pular conteúdo. */
	function pageMove(forward: boolean, extend: boolean) {
		return (v: EditorView) => {
			const body = bodyEl;
			if (!body) return false;
			const { state } = v;
			const main = state.selection.main;
			if (!extend && !main.empty) {
				const sel = EditorSelection.create(
					state.selection.ranges.map((r) => EditorSelection.cursor(forward ? r.to : r.from)),
					state.selection.mainIndex
				);
				v.dispatch({ selection: sel, userEvent: 'select', scrollIntoView: true });
				return true;
			}
			const br = body.getBoundingClientRect();
			const top = br.top, bottom = br.top + body.clientHeight;
			const lh = v.defaultLineHeight; // já em px de tela (medido via getBoundingClientRect)
			const dist = Math.max(lh, body.clientHeight - 2 * lh);
			const start = v.coordsAtPos(main.head);
			const content = v.contentDOM.getBoundingClientRect();
			const goal = main.goalColumn ?? (start ? start.left - content.left : 0);
			const mid = start ? (start.top + start.bottom) / 2 : v.documentTop + v.lineBlockAt(main.head).top + lh / 2;
			const y = Math.min(Math.max(mid, top + lh / 2), bottom - lh / 2);
			const before = body.scrollTop;
			body.scrollTop = before + (forward ? dist : -dist);
			const moved = body.scrollTop - before;
			let head: number;
			let wantVisible = true;
			if (moved === 0) head = forward ? state.doc.length : 0;
			else {
				const docTop = v.documentTop;
				const blk = v.elementAtHeight(Math.max(0, y - docTop));
				if (blk.type === BlockType.Text) head = v.posAtCoords({ x: content.left + goal, y }, false);
				else {
					// widget de bloco na altura do caret: vai pro lado visível dele (fora do widget)
					const after = Math.min(blk.to + 1, state.doc.length);
					const prev = Math.max(blk.from - 1, 0);
					const afterVisible = docTop + blk.bottom + lh <= bottom;
					const prevVisible = docTop + blk.top - lh >= top;
					head = forward ? (afterVisible || !prevVisible ? after : prev) : prevVisible || !afterVisible ? prev : after;
					wantVisible = head === after ? afterVisible : prevVisible;
				}
			}
			const sel = EditorSelection.create(
				state.selection.ranges.map((r, i) => {
					let h = head, g: number | undefined = goal;
					if (i !== state.selection.mainIndex) {
						const m = v.moveVertically(r, forward, Math.abs(moved) || dist);
						h = m.head;
						g = m.goalColumn;
					}
					return extend ? EditorSelection.range(r.anchor, h, g) : EditorSelection.cursor(h, 0, undefined, g);
				}),
				state.selection.mainIndex
			);
			// caret visível: fica onde está na tela mesmo se o layout mudar (tabela
			// que fecha). Linha ainda não renderizada dá posição aproximada: só
			// garante o caret na tela, com a menor rolagem extra.
			const end = v.coordsAtPos(head);
			const keep = !!end && end.top >= top && end.bottom <= bottom;
			v.dispatch({
				selection: sel,
				userEvent: 'select',
				effects: keep
					? EditorView.scrollIntoView(head, { y: 'start', yMargin: end!.top - top })
					: wantVisible
						? EditorView.scrollIntoView(head)
						: undefined
			});
			return true;
		};
	}

	const MD_PREFIX_NODES = new Set(['QuoteMark', 'ListMark', 'TaskMarker', 'HeaderMark']);

	/** Início do conteúdo da linha, depois de "> ", "- ", "1. ", "[ ] ", "# ". */
	function mdContentStart(state: EditorStateType, line: Line): number {
		let end = line.from;
		syntaxTree(state).iterate({
			from: line.from,
			to: line.to,
			enter(n) {
				if (!MD_PREFIX_NODES.has(n.name) || n.from < line.from || n.to > line.to) return;
				if (/^\s*$/.test(state.sliceDoc(end, n.from))) end = n.to;
			}
		});
		if (end === line.from) return line.from;
		return end + /^\s*/.exec(state.sliceDoc(end, line.to))![0].length;
	}

	/** Home: primeiro vai pro início do conteúdo (depois do marcador), o
	 *  segundo vai pro começo da linha. */
	function smartHome(extend: boolean) {
		return (v: EditorView) => {
			const { state } = v;
			const sel = EditorSelection.create(
				state.selection.ranges.map((r) => {
					const line = state.doc.lineAt(r.head);
					const start = EditorSelection.cursor(r.head, r.assoc);
					let target = v.moveToLineBoundary(start, false).head;
					if (target === r.head && r.head !== line.from) target = v.moveToLineBoundary(start, false, false).head;
					if (target === line.from) {
						const content = mdContentStart(state, line);
						if (content > line.from && r.head !== content) target = content;
					}
					return extend ? EditorSelection.range(r.anchor, target) : EditorSelection.cursor(target, 1);
				}),
				state.selection.mainIndex
			);
			if (sel.eq(state.selection)) return false;
			v.dispatch({ selection: sel, scrollIntoView: true, userEvent: 'select' });
			return true;
		};
	}

	const INLINE_MD = new Set(['Emphasis', 'StrongEmphasis', 'Strikethrough', 'InlineCode']);
	const INLINE_MARK = new Set(['EmphasisMark', 'StrikethroughMark', 'CodeMark']);
	type MdMark = { from: number; to: number; pFrom: number; pTo: number };

	function inlineMarks(state: EditorStateType, line: Line): MdMark[] {
		const out: MdMark[] = [];
		syntaxTree(state).iterate({
			from: line.from,
			to: line.to,
			enter(n) {
				const p = n.node.parent;
				if (INLINE_MARK.has(n.name) && p && INLINE_MD.has(p.name)) {
					out.push({ from: n.from, to: n.to, pFrom: p.from, pTo: p.to });
				}
			}
		});
		return out;
	}

	/** Alvo de Ctrl+Backspace/Delete no estilo Windows, pulando marcadores. */
	function wordTarget(state: EditorStateType, head: number, forward: boolean, marks: MdMark[], line: Line): number {
		const cat = state.charCategorizer(head);
		const limit = forward ? line.to : line.from;
		const markAt = (p: number) => marks.find((m) => (forward ? m.from <= p && p < m.to : m.from < p && p <= m.to));
		const ch = (p: number) => (forward ? state.sliceDoc(p, p + 1) : state.sliceDoc(p - 1, p));
		const step = (p: number) => (forward ? p + 1 : p - 1);
		let pos = head;
		if (!forward) {
			while (pos !== limit) {
				const m = markAt(pos);
				if (m) {
					pos = m.from;
					continue;
				}
				if (cat(ch(pos)) === CharCategory.Space) pos = step(pos);
				else break;
			}
			const c0 = pos !== limit ? cat(ch(pos)) : null;
			while (pos !== limit && !markAt(pos) && cat(ch(pos)) === c0) pos = step(pos);
		} else {
			while (pos !== limit) {
				const m = markAt(pos);
				if (m) {
					pos = m.to;
					continue;
				}
				break;
			}
			const c0 = pos !== limit ? cat(ch(pos)) : null;
			if (c0 !== CharCategory.Space) while (pos !== limit && !markAt(pos) && cat(ch(pos)) === c0) pos = step(pos);
			while (pos !== limit && !markAt(pos) && cat(ch(pos)) === CharCategory.Space) pos = step(pos);
		}
		return pos;
	}

	/** Ctrl+Backspace/Ctrl+Delete sem desbalancear ** / * / ~~ / ` . */
	function mdDeleteWordChanges(
		state: EditorStateType,
		head: number,
		forward: boolean
	): { from: number; to: number }[] | null {
		const line = state.doc.lineAt(head);
		if (head === (forward ? line.to : line.from)) return null; // junção de linhas: comando padrão
		const marks = inlineMarks(state, line);
		const target = wordTarget(state, head, forward, marks, line);
		let from = Math.min(head, target);
		let to = Math.max(head, target);
		if (from === to) return null;
		// nó cujo conteúdo inteiro cai no intervalo: apaga o nó todo, marcadores incluídos
		const byNode = new Map<string, MdMark[]>();
		for (const m of marks) {
			const k = `${m.pFrom}:${m.pTo}`;
			byNode.set(k, [...(byNode.get(k) ?? []), m]);
		}
		const emptied = new Set<string>();
		// Repete até estabilizar: esvaziar um nó interno (***x***) amplia o
		// intervalo e pode esvaziar o externo também.
		for (let grew = true; grew; ) {
			grew = false;
			for (const [k, ms] of byNode) {
				if (ms.length < 2 || emptied.has(k)) continue;
				const cFrom = ms[0].to;
				const cTo = ms[ms.length - 1].from;
				if (from <= cFrom && to >= cTo && (from < cTo || to > cFrom)) {
					emptied.add(k);
					from = Math.min(from, ms[0].pFrom);
					to = Math.max(to, ms[0].pTo);
					grew = true;
				}
			}
		}
		// marcadores de nós que continuam existindo nunca são apagados
		const keep = marks.filter((m) => !emptied.has(`${m.pFrom}:${m.pTo}`) && m.from < to && m.to > from);
		// Ctrl+Backspace antes de um fechamento: tira o espaço que ficaria colado nele (**a b|** -> **a**)
		if (!forward) {
			const closing = marks.some(
				(m) =>
					m.from > m.pFrom &&
					!emptied.has(`${m.pFrom}:${m.pTo}`) &&
					(m.from === to || (m.to === to && m.from >= from))
			);
			if (closing) while (from > line.from && /\s/.test(state.sliceDoc(from - 1, from))) from--;
		}
		const changes: { from: number; to: number }[] = [];
		let cur = from;
		for (const m of keep.sort((a, b) => a.from - b.from)) {
			if (m.from > cur) changes.push({ from: cur, to: m.from });
			cur = Math.max(cur, m.to);
		}
		if (cur < to) changes.push({ from: cur, to });
		return changes.length ? changes : null;
	}

	function touchesDataChip(v: EditorView, head: number, forward: boolean): boolean {
		return v.state.facet(EditorView.atomicRanges).some((atoms) => {
			let hit = false;
			atoms(v).between(head, head, (from, to, value) => {
				if (value === dataAtomMark && head === (forward ? from : to)) hit = true;
			});
			return hit;
		});
	}

	/** Com vários cursores cada um é tratado isoladamente, numa única
	 *  transação (um passo de undo). Cursor sem alvo próprio (início/fim de
	 *  linha, fim do documento) apaga um caractere, como o comando padrão. */
	function mdDeleteWord(forward: boolean) {
		return (v: EditorView) => {
			const { state } = v;
			const ranges = state.selection.ranges;
			if (state.readOnly || (ranges.length === 1 && !ranges[0].empty)) return false;
			const plan = new Map<SelectionRange, { from: number; to: number }[]>();
			for (const r of ranges) {
				if (!r.empty) continue;
				// colado num chip de URI: o comando padrão apaga a URI inteira
				// (o daqui cortaria só um pedaço do base64)
				if (touchesDataChip(v, r.head, forward)) continue;
				const changes = mdDeleteWordChanges(state, r.head, forward);
				if (changes) plan.set(r, changes);
			}
			if (!plan.size) return false; // nada a tratar: comando padrão
			v.dispatch(
				state.changeByRange((r) => {
					const changes =
						plan.get(r) ??
						(!r.empty
							? [{ from: r.from, to: r.to }]
							: forward
								? [{ from: r.head, to: Math.min(state.doc.length, r.head + 1) }]
								: [{ from: Math.max(0, r.head - 1), to: r.head }]);
					const cs = state.changes(changes);
					return { changes: cs, range: EditorSelection.cursor(cs.mapPos(r.head, -1)) };
				}),
				{ scrollIntoView: true, userEvent: forward ? 'delete.forward' : 'delete.backward' }
			);
			return true;
		};
	}

	function markerRun(text: string, ch: string) {
		let n = 0;
		while (n < text.length && text[n] === ch) n++;
		return n;
	}

	/** Ctrl+B / Ctrl+I: liga/desliga ** ou * em volta da seleção. */
	function toggleWrap(m: string) {
		const ch = m[0];
		return (v: EditorView) => {
			v.dispatch(
				v.state.changeByRange((r) => {
					const before = v.state.sliceDoc(Math.max(0, r.from - 3), r.from).split('').reverse().join('');
					const nb = markerRun(before, ch);
					const na = markerRun(v.state.sliceDoc(r.to, r.to + 3), ch);
					const wrapped = m.length === 1 ? (nb === 1 || nb === 3) && (na === 1 || na === 3) : nb >= 2 && na >= 2;
					if (wrapped) {
						return {
							changes: [
								{ from: r.from - m.length, to: r.from },
								{ from: r.to, to: r.to + m.length }
							],
							range: EditorSelection.range(r.from - m.length, r.to - m.length)
						};
					}
					return {
						changes: [
							{ from: r.from, insert: m },
							{ from: r.to, insert: m }
						],
						range: EditorSelection.range(r.from + m.length, r.to + m.length)
					};
				}),
				{ userEvent: 'input', scrollIntoView: true }
			);
			return true;
		};
	}

	/** Ctrl+K: [seleção]() com o caret dentro dos parênteses. */
	function insertLink(v: EditorView) {
		v.dispatch(
			v.state.changeByRange((r) => ({
				changes: [
					{ from: r.from, insert: '[' },
					{ from: r.to, insert: ']()' }
				],
				range: EditorSelection.cursor(r.empty ? r.from + 1 : r.to + 3)
			})),
			{ userEvent: 'input' }
		);
		return true;
	}

	/** Enter numa linha da tabela cria uma linha vazia abaixo (sem partir a
	 *  linha); Enter numa linha vazia sai da tabela. */
	function tableEnterAt(
		state: EditorStateType,
		head: number
	): { change: { from: number; to?: number; insert: string }; anchor: number } | null {
		const line = state.doc.lineAt(head);
		let n: SyntaxNode | null = syntaxTree(state).resolveInner(line.to, -1);
		while (n && n.name !== 'TableRow' && n.name !== 'TableHeader' && n.name !== 'Table') n = n.parent;
		if (!n || n.name !== 'TableRow' || !n.parent) return null; // cabeçalho/delimitador: Enter normal
		if (head < n.from) return null; // caret no prefixo ("> ", recuo)
		const header = n.parent.getChild('TableHeader');
		if (!header) return null;
		const cols = rowSlots(header).length;
		const prefix = line.text.slice(0, Math.max(0, n.from - line.from));
		if (/^\s*\|?(\s*\|)*\s*$/.test(line.text.slice(prefix.length))) {
			const insert = prefix.trimEnd() + '\n' + prefix; // linha em branco encerra a tabela; caret na linha seguinte
			return { change: { from: line.from, to: line.to, insert }, anchor: line.from + insert.length };
		}
		const row = '\n' + prefix + '|' + '  |'.repeat(cols);
		return { change: { from: line.to, insert: row }, anchor: line.to + 1 + prefix.length + 2 };
	}

	/** Com vários cursores, cada um é tratado isoladamente numa única transação:
	 *  os que estão numa linha de tabela seguem a regra acima; os demais
	 *  recebem uma quebra de linha simples (mantendo o recuo da linha). */
	function tableEnter(v: EditorView): boolean {
		const { state } = v;
		const plan = new Map<SelectionRange, NonNullable<ReturnType<typeof tableEnterAt>>>();
		for (const r of state.selection.ranges) {
			if (!r.empty) continue;
			const hit = tableEnterAt(state, r.head);
			if (hit) plan.set(r, hit);
		}
		if (!plan.size) return false; // nenhum cursor em linha de tabela: Enter normal
		v.dispatch(
			state.changeByRange((r) => {
				const hit = plan.get(r);
				if (hit) return { changes: hit.change, range: EditorSelection.cursor(hit.anchor) };
				const indent = /^\s*/.exec(state.doc.lineAt(r.from).text)![0];
				const insert = '\n' + indent;
				return { changes: { from: r.from, to: r.to, insert }, range: EditorSelection.cursor(r.from + insert.length) };
			}),
			{ userEvent: 'input', scrollIntoView: true }
		);
		return true;
	}

	// Num Compartment para poder trocar fonte/tamanho/espaçamento em tempo
	// real (configurações) sem recriar o editor — preserva cursor, seleção
	// e histórico de undo/redo.
	const fontCompartment = new Compartment();
	// Idem pra quebra de linha (Configurações → Editor) — desligar evita um
	// problema conhecido do CodeMirror de clique/Home/End errando a linha
	// em parágrafos que quebram, em documentos grandes.
	const wrapCompartment = new Compartment();
	// A paleta do highlight de sintaxe é fixa (claro/escuro), não uma das 9
	// cores do tema — precisa reconfigurar quando o tema muda de claro pra
	// escuro (ou vice-versa), incluindo o modo "Sistema".
	const highlightCompartment = new Compartment();
	// Linguagem do arquivo no modo texto (carregada sob demanda).
	const languageCompartment = new Compartment();
	const MONO_FONT = FONT_STACKS.mono;

	function buildEditorTheme() {
		return EditorView.theme({
			'&': { color: 'var(--text)', backgroundColor: 'transparent', fontSize: `${effectiveFontSize()}px` },
			'.cm-content': {
				padding: '32px 40px 80px',
				fontFamily: mode === 'text' ? MONO_FONT : effectiveFontFamily(),
				caretColor: 'var(--text)'
			},
			'.cm-line': { padding: '0' },
			'.cm-scroller': { fontFamily: 'inherit', lineHeight: String(effectiveLineHeight()) },
			'&.cm-focused': { outline: 'none' },
			// Cursores e seleções desenhados pelo drawSelection — só tokens do tema.
			// !important porque o baseTheme do CodeMirror usa seletores mais específicos (claro/escuro).
			'.cm-cursor, .cm-dropCursor': { borderLeftColor: 'var(--text)' },
			'.cm-selectionBackground, &.cm-focused > .cm-scroller > .cm-selectionLayer .cm-selectionBackground': {
				backgroundColor: 'color-mix(in srgb, var(--accent) 30%, transparent) !important'
			},
			'.cm-selectionMatch': { backgroundColor: 'color-mix(in srgb, var(--accent) 18%, transparent)' },
			'.cm-searchMatch': {
				backgroundColor: 'color-mix(in srgb, var(--accent) 22%, transparent)',
				outline: '1px solid color-mix(in srgb, var(--accent) 45%, transparent)'
			},
			'.cm-searchMatch.cm-searchMatch-selected': {
				backgroundColor: 'color-mix(in srgb, var(--accent) 45%, transparent)'
			}
		});
	}

	/** Palavra para o Ctrl+D: letras e números Unicode (ação, João) já contam
	 *  como palavra no categorizador do CodeMirror; aqui entram também as marcas
	 *  combinantes (acento decomposto, NFD — comum em arquivos vindos do macOS). */
	const COMBINING_MARKS = Array.from({ length: 0x70 }, (_, i) => String.fromCharCode(0x300 + i)).join('');
	const wordCharsData = EditorState.languageData.of(() => [{ wordChars: COMBINING_MARKS }]);

	/** Comandos de multi-cursor, ligados aos atalhos personalizáveis. */
	const EDITOR_COMMANDS: Partial<Record<CommandId, (v: EditorView) => boolean>> = {
		selectNextOccurrence,
		selectAllOccurrences: selectSelectionMatches,
		undoSelection,
		addCursorAbove,
		addCursorBelow,
		selectLine
	};

	/** Lê o atalho vigente (matchesShortcut) a cada tecla, então a
	 *  personalização vale sem recriar o editor. Prec.high: precisa vencer o
	 *  defaultKeymap (ex.: Ctrl+L) e o handler global de +page.svelte. */
	const editorShortcuts = Prec.high(
		EditorView.domEventHandlers({
			keydown(e, v) {
				if (e.isComposing) return false;
				for (const id of Object.keys(EDITOR_COMMANDS) as CommandId[]) {
					if (matchesShortcut(e, id) && EDITOR_COMMANDS[id]!(v)) {
						e.preventDefault();
						return true;
					}
				}
				return false;
			}
		})
	);

	let saveTimer: ReturnType<typeof setTimeout> | undefined;
	// Há edição ainda não gravada (autosave agendado ou em andamento).
	let savePending = false;
	// EOL do arquivo ao abrir: o CodeMirror normaliza tudo para "\n", então
	// reaplicamos o formato original na hora de gravar (ver eol.ts).
	let eol: Eol = 'lf';

	async function runSave() {
		if (!view) return;
		savePending = false;
		const hadFocus = view.hasFocus;
		saving = true;
		try {
			await onSave(applyEol(view.state.doc.toString(), eol));
		} catch (e) {
			console.error('Falha ao salvar:', e);
		} finally {
			saving = false;
			if (hadFocus && view && !view.hasFocus) view.focus();
		}
	}

	function scheduleSave() {
		clearTimeout(saveTimer);
		savePending = true;
		saveTimer = setTimeout(runSave, 500);
	}

	/** Grava agora se houver edição pendente; resolve quando o onSave terminou.
	 *  Usado ao fechar aba/janela, para não perder o que está no debounce. */
	export async function flushSave(): Promise<void> {
		clearTimeout(saveTimer);
		if (!savePending) return;
		await runSave();
	}

	/** Texto atual do editor (quebras normalizadas em "\n"). */
	export function getText(): string {
		const state = view?.state ?? hibernated;
		return state ? state.doc.toString() : content;
	}

	function computeStats(state: EditorStateType): DocStats {
		const doc = state.doc;
		let selectedChars = 0;
		for (const range of state.selection.ranges) selectedChars += range.to - range.from;
		return {
			lines: doc.lines,
			currentLine: doc.lineAt(state.selection.main.head).number,
			chars: doc.length,
			selectedChars
		};
	}

	let statsRaf = 0;
	function scheduleStats() {
		cancelAnimationFrame(statsRaf);
		statsRaf = requestAnimationFrame(() => {
			if (view) onStats?.(computeStats(view.state));
		});
	}

	/** Aba fora de vista há esse tempo libera o editor (DOM e plugins). */
	const HIBERNATE_MS = 5 * 60 * 1000;
	let hibernateTimer: ReturnType<typeof setTimeout> | undefined;
	/** Estado (texto, seleção, desfazer) da aba em repouso, sem EditorView. */
	let hibernated: EditorStateType | null = null;
	/** Primeira linha visível e sua distância ao topo da área rolável. Quem rola
	 *  é o `.body`, não o `.cm-scroller`, então o scrollSnapshot() do CodeMirror
	 *  não serve aqui; e a aba escondida já não informa a própria rolagem. */
	let scrollAnchor: { pos: number; offset: number } | null = null;
	/** Modo texto: pode terminar de carregar com a aba em repouso. */
	let textLanguage: Extension | null = null;

	function rememberScroll() {
		if (!view || !bodyEl?.clientHeight) return;
		const top = bodyEl.getBoundingClientRect().top;
		const block = view.lineBlockAtHeight(top - view.documentTop);
		scrollAnchor = { pos: block.from, offset: view.documentTop + block.top - top };
	}

	/** Descarta o EditorView e o que estiver agendado em torno dele. */
	function disposeView() {
		cancelAnimationFrame(statsRaf);
		clearTimeout(refreshTimer);
		releasePointer?.();
		pointerSelecting = false;
		setHoveredCodeWrap(null);
		view?.destroy();
		view = null;
	}

	async function hibernate() {
		const current = view;
		if (!current) return;
		await flushSave();
		// a aba pode ter voltado ou sido fechada enquanto gravava
		if (view !== current || active) return;
		hibernated = current.state;
		disposeView();
	}

	function wake() {
		if (!hibernated || !editorHost) return;
		view = new EditorView({ state: hibernated, parent: editorHost });
		hibernated = null;
		// as configurações podem ter mudado sem editor para recebê-las
		view.dispatch({
			effects: [
				fontCompartment.reconfigure(buildEditorTheme()),
				wrapCompartment.reconfigure(settings.lineWrapping ? EditorView.lineWrapping : []),
				highlightCompartment.reconfigure(
					syntaxHighlighting(highlightStyleFor(isDarkThemeActive(settings.themeId)))
				),
				...(textLanguage ? [languageCompartment.reconfigure(textLanguage)] : []),
				...(scrollAnchor
					? [EditorView.scrollIntoView(scrollAnchor.pos, { y: 'start', yMargin: scrollAnchor.offset })]
					: [])
			]
		});
	}

	function destroyEditor() {
		clearTimeout(saveTimer);
		clearTimeout(hibernateTimer);
		// Rede de segurança: se ainda há edição pendente (o fluxo normal já faz
		// flushSave antes), grava o último texto antes de descartar o editor.
		const state = view?.state ?? hibernated;
		if (savePending && state) {
			savePending = false;
			const text = applyEol(state.doc.toString(), eol);
			Promise.resolve(onSave(text)).catch((e) => console.error('Falha ao salvar:', e));
		}
		disposeView();
		hibernated = null;
		revokeBlobUrls();
	}

	function createEditor(doc: string, basePath: string) {
		destroyEditor();
		if (!editorHost) return;
		const isText = mode === 'text';
		eol = detectEol(doc);
		view = new EditorView({
			parent: editorHost,
			state: EditorState.create({
				doc,
				extensions: [
					history(),
					EditorState.allowMultipleSelections.of(true),
					// Renumera listas ordenadas após edição do usuário, no mesmo passo de undo.
					// sequential: os changes são relativos ao doc já editado e a seleção é mapeada.
					// (só no modo markdown)
					...(isText
						? []
						: [
								EditorState.transactionFilter.of((tr) => {
									const changes = renumberForTransaction(tr);
									return changes ? [tr, { changes, sequential: true }] : tr;
								})
							]),
					drawSelection(),
					highlightSelectionMatches({ minSelectionLength: 2 }),
					wordCharsData,
					editorShortcuts,
					// Alt+clique adiciona cursor; Ctrl+clique continua sendo "editar o link".
					EditorView.clickAddsSelectionRange.of((e) => e.altKey),
					// Keymap único e ordenado: com addKeymap: false o markdown não
					// registra o próprio (em Prec.high), então o Enter da tabela vence.
					keymap.of([
						...(isText
							? []
							: [
									{ key: 'Enter', run: tableEnter },
									{ key: 'Mod-b', run: toggleWrap('**'), preventDefault: true },
									{ key: 'Mod-i', run: toggleWrap('*'), preventDefault: true },
									{ key: 'Mod-k', run: insertLink, preventDefault: true }
								]),
						{ key: 'Home', run: smartHome(false), shift: smartHome(true), preventDefault: true },
						{ key: 'PageDown', run: pageMove(true, false), shift: pageMove(true, true), preventDefault: true },
						{ key: 'PageUp', run: pageMove(false, false), shift: pageMove(false, true), preventDefault: true },
						{ win: 'Mod-ArrowRight', run: cursorGroupForwardWin, shift: selectGroupForwardWin, preventDefault: true },
						{ win: 'Mod-Backspace', linux: 'Mod-Backspace', run: mdDeleteWord(false) },
						{ win: 'Mod-Delete', linux: 'Mod-Delete', run: mdDeleteWord(true) },
						{ win: 'Ctrl-Shift-z', run: redo, preventDefault: true },
						// Esc só interfere com vários cursores (volta a um); com um só, segue o padrão.
						{ key: 'Escape', run: (v) => v.state.selection.ranges.length > 1 && simplifySelection(v) },
						...(isText ? [] : markdownKeymap),
						indentWithTab,
						...defaultKeymap,
						...historyKeymap
					]),
					// Modo markdown: parser + live preview. Modo texto: só a linguagem
					// do arquivo (compartment, carregada sob demanda logo abaixo).
					...(isText
						? [languageCompartment.of([])]
						: [markdown({ extensions: GFM, codeLanguages, addKeymap: false }), livePreviewField(basePath)]),
					wrapCompartment.of(settings.lineWrapping ? EditorView.lineWrapping : []),
					fontCompartment.of(buildEditorTheme()),
					highlightCompartment.of(syntaxHighlighting(highlightStyleFor(isDarkThemeActive(settings.themeId)))),
					EditorView.updateListener.of((u) => {
						if (u.docChanged && scrollAnchor) scrollAnchor.pos = u.changes.mapPos(scrollAnchor.pos);
						if (u.docChanged) scheduleSave();
						if (u.docChanged || u.selectionSet) scheduleStats();
					}),
					EditorView.domEventObservers({
						mousedown(e, v) {
							// o botão "copiar" do bloco de código não é gesto de seleção
							if (e.button === 0 && !(e.target instanceof Element && e.target.closest('.cm-md-code-btn'))) armPointerFreeze(v);
						},
						// botão "copiar" do bloco de código só aparece com o ponteiro sobre o bloco
						mouseover(e) {
							setHoveredCodeWrap(codeBlockWrap(e.target instanceof Element ? e.target : null));
						},
						mouseleave() {
							setHoveredCodeWrap(null);
						}
					}),
					...(isText ? [] : [EditorView.domEventHandlers({ mousedown: linkClickHandler(basePath) })])
				]
			})
		});
		onStats?.(computeStats(view.state));
		if (isText) {
			loadTextLanguage(basePath).then((lang) => {
				textLanguage = lang;
				if (lang) view?.dispatch({ effects: languageCompartment.reconfigure(lang) });
			});
		}
	}

	$effect(() => {
		// Roda uma única vez, na criação da instância: cada aba tem sua
		// própria instância pra vida inteira (o Svelte usa um id estável
		// como chave — ver +page.svelte). A criação inteira fica fora da
		// reatividade: ela lê path/content e também settings (fonte, tema,
		// quebra de linha) — se isso virasse dependência, mudar uma
		// configuração recriaria o editor do zero, perdendo cursor/undo, em
		// vez de passar pelos compartments.
		editorHost;
		untrack(() => createEditor(content, path));
	});

	$effect(() => {
		return () => destroyEditor();
	});

	// Fonte/tamanho/espaçamento das configurações mudam em tempo real, sem
	// recriar o editor (preserva cursor, seleção e histórico de undo). O
	// tema ativo também entra nas dependências: ele pode definir sua própria
	// fonte/tamanho (ver effectiveFontFamily/effectiveFontSize/etc.).
	$effect(() => {
		settings.themeId;
		settings.fontFamily;
		settings.customFontFamily;
		settings.fontSize;
		settings.lineHeight;
		view?.dispatch({ effects: fontCompartment.reconfigure(buildEditorTheme()) });
	});

	// O zoom é CSS no .doc-host: o CodeMirror não percebe sozinho a mudança.
	$effect(() => {
		zoom;
		view?.requestMeasure();
	});

	$effect(() => {
		const wrap = settings.lineWrapping;
		if (!view) return;
		view.dispatch({ effects: wrapCompartment.reconfigure(wrap ? EditorView.lineWrapping : []) });
	});

	function reconfigureHighlight() {
		view?.dispatch({
			effects: highlightCompartment.reconfigure(
				syntaxHighlighting(highlightStyleFor(isDarkThemeActive(settings.themeId)))
			)
		});
	}

	$effect(() => {
		settings.themeId;
		reconfigureHighlight();
	});

	// No modo "Sistema" o claro/escuro depende do SO, não de `settings` —
	// escuta a mudança diretamente pra recolorir o highlight sem precisar
	// trocar de aba/reabrir o arquivo.
	$effect(() => {
		if (typeof window === 'undefined' || !window.matchMedia) return;
		const media = window.matchMedia('(prefers-color-scheme: dark)');
		const onChange = () => {
			if (settings.themeId === 'system') reconfigureHighlight();
		};
		media.addEventListener('change', onChange);
		return () => media.removeEventListener('change', onChange);
	});

	// A instância continua montada quando a aba não está ativa (ver `active`
	// acima); fora de vista por HIBERNATE_MS, só o estado é mantido. Ao voltar,
	// recria o editor se preciso e reemite as estatísticas, já que nenhuma
	// mudança de documento/seleção acontece só por ficar visível de novo.
	$effect(() => {
		if (!active) {
			hibernateTimer = setTimeout(hibernate, HIBERNATE_MS);
			return () => clearTimeout(hibernateTimer);
		}
		untrack(wake);
		if (view) onStats?.(computeStats(view.state));
	});

	/** Clique na lateral/abaixo do texto: posiciona o caret na linha mais
	 *  próxima. No mousedown (não no click): um arrasto que termina aqui
	 *  não pode desfazer a seleção. */
	function onBodyMouseDown(e: MouseEvent) {
		if (!view || !bodyEl || e.button !== 0 || e.defaultPrevented) return;
		// alvo desanexado: o widget (ex.: tabela) já tratou o clique e saiu do DOM
		const target = e.target as HTMLElement | null;
		if (!target?.isConnected || target.closest('.cm-editor')) return;
		const br = bodyEl.getBoundingClientRect();
		if (e.clientX >= br.left + bodyEl.clientLeft + bodyEl.clientWidth) return; // scrollbar do .body
		e.preventDefault();
		const r = view.contentDOM.getBoundingClientRect();
		const x = Math.min(Math.max(e.clientX, r.left + 1), r.right - 1);
		const y = Math.min(Math.max(e.clientY, r.top + 1), r.bottom - 1);
		const pos = view.posAtCoords({ x, y }) ?? view.state.doc.length;
		armPointerFreeze(view);
		view.focus();
		view.dispatch({
			selection: e.shiftKey ? view.state.selection.main.extend(pos) : { anchor: pos },
			userEvent: 'select.pointer'
		});
	}
</script>

<svelte:window onkeydown={onWindowKeydown} onkeyup={onWindowKeyup} onblur={onWindowBlur} />

<div class="view">
	{#if showLargeNotice}
		<div class="large-notice" role="status">
			<p>{t('editor.largeFileNotice', { size: formatMegabytes(fileBytes) })}</p>
			<button
				type="button"
				class="large-notice-close"
				onclick={dismissLargeNotice}
				aria-label={t('editor.dismissNotice')}
				title={t('editor.dismissNotice')}
			>
				<Icon name="close" size={14} />
			</button>
		</div>
	{/if}
	<!-- o indicador de gravação se ancora aqui, para não cobrir a faixa -->
	<div class="stage">
		<span class="status" hidden={!saving}>{t('editor.saving')}</span>
		<div
			class="body"
			bind:this={bodyEl}
			onscroll={rememberScroll}
			onmousedown={onBodyMouseDown}
			onkeydown={() => {}}
			role="presentation"
		>
			<div
				class="doc-host"
				style="zoom: {zoom}%; max-width: {effectiveContentWidth()};"
				bind:this={editorHost}
			></div>
		</div>
	</div>
</div>

<style>
	.view {
		display: flex;
		flex-direction: column;
		height: 100%;
		min-width: 0;
	}

	.large-notice {
		display: flex;
		align-items: center;
		gap: 12px;
		padding: 4px 8px 4px 16px;
		color: var(--text-muted);
		font-size: 12px;
		background: var(--surface);
		border-bottom: 1px solid var(--border);
	}

	.large-notice p {
		flex: 1;
		min-width: 0;
		margin: 0;
	}

	.large-notice-close {
		display: inline-flex;
		flex-shrink: 0;
		padding: 4px;
		border: none;
		border-radius: 4px;
		background: transparent;
		color: var(--text-muted);
		cursor: pointer;
	}

	.large-notice-close:hover {
		background: var(--hover);
		color: var(--text);
	}

	.large-notice-close:focus-visible {
		outline: 2px solid var(--accent);
		outline-offset: -2px;
	}

	.stage {
		position: relative;
		display: flex;
		flex: 1;
		flex-direction: column;
		min-width: 0;
		min-height: 0;
	}

	.status {
		position: absolute;
		top: 10px;
		right: 16px;
		color: var(--text-muted);
		font-size: 12px;
		background: var(--surface);
		border: 1px solid var(--border);
		border-radius: 4px;
		padding: 2px 10px;
		z-index: 1;
	}

	.body {
		flex: 1;
		min-width: 0;
		min-height: 0;
		overflow-y: auto;
		overflow-x: hidden;
		/* a ancoragem de scroll é do CodeMirror; a nativa do Chromium brigaria com ela */
		overflow-anchor: none;
	}

	.doc-host {
		/* max-width vem das configurações (largura do conteúdo), via style inline. */
		margin: 0 auto;
	}

	/* Altura automática (sem scroll próprio): um único scroll, o do `.body`
	   acima, em vez de dois scrolls aninhados brigando pelo mesmo espaço. */
	.doc-host :global(.cm-editor) {
		height: auto;
	}

	.doc-host :global(.cm-scroller) {
		overflow: visible;
	}

	:global(.cm-heading) {
		font-weight: 700;
		line-height: 1.3;
	}

	:global(.cm-heading-1) {
		font-size: 2em;
	}
	:global(.cm-heading-2) {
		font-size: 1.5em;
	}
	:global(.cm-heading-3) {
		font-size: 1.17em;
	}
	:global(.cm-heading-4) {
		font-size: 1em;
	}
	:global(.cm-heading-5) {
		font-size: 0.83em;
	}
	:global(.cm-heading-6) {
		font-size: 0.67em;
	}

	:global(.cm-md-mark) {
		color: var(--text-muted);
	}

	:global(.cm-md-strong) {
		font-weight: 700;
	}

	:global(.cm-md-em) {
		font-style: italic;
	}

	:global(.cm-md-strike) {
		text-decoration: line-through;
	}

	:global(.cm-md-code) {
		font-family:
			ui-monospace, SFMono-Regular, Consolas, 'Liberation Mono', Menlo, monospace;
		font-size: 0.9em;
		background: var(--surface);
		border-radius: 4px;
		padding: 0.1em 0.3em;
	}

	/* Chip no lugar de uma URI data: gigante. Mesma caixa do código inline,
	 * texto apagado: é uma marca, não conteúdo. */
	:global(.cm-md-data-chip) {
		font-size: 0.85em;
		color: var(--text-muted);
		background: var(--surface);
		border-radius: 4px;
		padding: 0.1em 0.3em;
		white-space: nowrap;
	}

	:global(.cm-md-link) {
		color: var(--accent);
		text-decoration: underline;
		text-underline-offset: 2px;
	}

	/* Só o link fora de edição navega no clique. */
	:global(.cm-md-link-live) {
		cursor: pointer;
	}

	/* Com Ctrl/Cmd pressionado o link vira "editável" em vez de "clicável". */
	:global(.modifier-down .cm-md-link-live) {
		cursor: text;
	}

	:global(.cm-md-list-mark) {
		color: var(--accent);
	}

	:global(.cm-md-bullet) {
		color: var(--accent);
		font-weight: 700;
	}

	:global(.cm-md-task) {
		font-family:
			ui-monospace, SFMono-Regular, Consolas, 'Liberation Mono', Menlo, monospace;
	}

	:global(.cm-md-task-done) {
		color: var(--text-muted);
		text-decoration: line-through;
	}

	/* Citação e bloco de código: SEM padding/border reais na linha — as duas
	 * coisas mexem na caixa que o CodeMirror usa pra medir a linha e mapear
	 * clique/Home/End em linha com quebra visual (bug real que já causou
	 * problema de digitação/seleção nesses blocos). Toda a moldura visual
	 * (barra lateral, bordas, cantos) vem de um `::before` posicionado —
	 * puramente visual, `pointer-events: none`, fora da conta do editor. */
	:global(.cm-md-quote-line) {
		position: relative;
		color: var(--text-muted);
	}

	:global(.cm-md-quote-line::before) {
		content: '';
		position: absolute;
		left: -12px;
		top: 0;
		bottom: 0;
		width: 3px;
		background: var(--border);
		pointer-events: none;
	}

	/* Aninhamento: uma barra por nível, copiadas pra esquerda via box-shadow
	 * (a mais interna fica junto do texto). O .cm-content tem 40px de padding. */
	:global(.cm-md-quote-d2::before) {
		box-shadow: -8px 0 0 var(--border);
	}

	:global(.cm-md-quote-d3::before) {
		box-shadow:
			-8px 0 0 var(--border),
			-16px 0 0 var(--border);
	}

	/* Sem font-size diferente aqui de propósito: uma linha com tamanho de
	 * fonte diferente das vizinhas é gatilho conhecido de erro de medição
	 * do CodeMirror em linha com quebra visual (clique/Home/End erram a
	 * linha) — a família monoespaçada sozinha, no mesmo tamanho, não tem
	 * esse problema. */
	/* Respiro interno: só padding (nunca margem vertical, o heightmap do
	 * CodeMirror mede com getBoundingClientRect). O horizontal é igual em
	 * edição e fora dela; o vertical entra na primeira/última linha visível.
	 *
	 * Fundo e moldura vivem no ::before, NÃO na linha: a linha com fundo
	 * opaco cobria a .cm-selectionLayer (que o CodeMirror pinta atrás do
	 * texto, z-index -1 dentro do stacking context do .cm-scroller). O
	 * ::before com z-index -50 entra nesse mesmo contexto (.cm-line e
	 * .cm-content não criam um), logo fica abaixo da seleção (-1 - posição
	 * da camada) e abaixo do texto: o fundo aparece, a seleção translúcida
	 * se pinta por cima dele e o texto/realce de sintaxe fica intacto. */
	:global(.cm-md-code-line) {
		position: relative;
		font-family:
			ui-monospace, SFMono-Regular, Consolas, 'Liberation Mono', Menlo, monospace;
	}

	/* Especificidade maior que a do tema do editor (`.ͼx .cm-line { padding: 0 }`). */
	:global(.cm-editor .cm-line.cm-md-code-line) {
		padding-left: 14px;
		padding-right: 14px;
	}

	:global(.cm-md-code-line::before) {
		content: '';
		position: absolute;
		inset: 0;
		z-index: -50;
		background: var(--surface);
		border-left: 1px solid var(--border);
		border-right: 1px solid var(--border);
		pointer-events: none;
	}

	/* Cerca escondida: bloco sem altura (não pode ter padding/margem). */
	:global(.cm-md-fence-hidden) {
		height: 0;
		margin: 0;
		padding: 0;
		overflow: hidden;
	}

	/* Wrapper do botão "copiar": altura zero, o botão flutua no canto
	 * superior direito do bloco (ghost, igual aos outros botões do app). */
	:global(.cm-md-code-btn-wrap) {
		position: relative;
		height: 0;
		margin: 0;
		padding: 0;
		z-index: 2;
	}

	:global(.cm-md-code-btn) {
		position: absolute;
		top: 8px;
		right: 10px;
		display: inline-flex;
		align-items: center;
		justify-content: center;
		padding: 4px;
		border: none;
		border-radius: 4px;
		background: transparent;
		color: var(--text-muted);
		cursor: pointer;
		opacity: 0;
		transition: opacity 0.12s;
	}

	:global(.cm-md-code-hover .cm-md-code-btn),
	:global(.cm-md-code-btn:focus-visible) {
		opacity: 1;
	}

	:global(.cm-md-code-btn:hover) {
		background: var(--hover);
		color: var(--text);
	}

	:global(.cm-md-code-btn:focus-visible) {
		outline: 2px solid var(--accent);
		outline-offset: 1px;
	}

	:global(.cm-md-code-btn-icon) {
		display: inline-flex;
		width: 14px;
		height: 14px;
	}

	:global(.cm-md-code-btn-icon svg) {
		width: 100%;
		height: 100%;
		fill: currentColor;
	}

	/* Primeira linha: reserva à direita o espaço do botão copiar (22px de
	 * botão + 10px de margem + folga) para o texto nunca ficar sob ele. */
	:global(.cm-editor .cm-line.cm-md-code-first) {
		padding-top: 8px;
		padding-right: 38px;
	}

	:global(.cm-editor .cm-line.cm-md-code-last) {
		padding-bottom: 8px;
	}

	:global(.cm-md-code-first::before) {
		border-top: 1px solid var(--border);
		border-top-left-radius: 6px;
		border-top-right-radius: 6px;
	}

	:global(.cm-md-code-last::before) {
		border-bottom: 1px solid var(--border);
		border-bottom-left-radius: 6px;
		border-bottom-right-radius: 6px;
	}

	/* Widgets de bloco: espaçamento só com padding. O CodeMirror mede a
	 * altura com getBoundingClientRect, que ignora margem — margem vertical
	 * aqui desalinha o heightmap (clique/setas/Home/End caem na linha errada). */
	:global(.cm-md-image-wrap) {
		display: block;
		margin: 0;
		padding: 0.4em 0;
	}

	:global(.cm-md-image) {
		display: block;
		max-width: 100%;
		border-radius: 4px;
		margin: 0;
	}

	:global(.cm-md-table-wrap) {
		margin: 0;
		padding: 0.75em 0;
		overflow-x: auto;
		/* impede o min-content da tabela de inflar a largura do .cm-content */
		contain: inline-size;
		white-space: normal;
		word-break: normal;
		overflow-wrap: break-word;
	}

	:global(.cm-md-table) {
		border-collapse: collapse;
		margin: 0;
		font-size: 0.95em;
	}

	:global(.cm-md-table th),
	:global(.cm-md-table td) {
		border: 1px solid var(--border);
		padding: 6px 10px;
		text-align: left;
		vertical-align: top;
		min-width: 3em;
	}

	:global(.cm-md-table th) {
		background: var(--surface);
		font-weight: 700;
	}

	/* célula vazia ainda ocupa a altura de uma linha */
	:global(.cm-md-table td:empty::after) {
		content: '\200b';
	}

	:global(.cm-md-table img.cm-md-cell-image) {
		display: inline-block;
		max-width: 100%;
		max-height: 12em;
		vertical-align: middle;
	}

	:global(.cm-md-table-in-quote) {
		position: relative;
		padding-left: 12px;
	}

	:global(.cm-md-table-in-quote::before) {
		content: '';
		position: absolute;
		left: 0;
		top: 0;
		bottom: 0;
		width: 3px;
		background: var(--border);
		pointer-events: none;
	}

	:global(.cm-md-hr-wrap) {
		margin: 0;
		padding: 1.5em 0;
	}

	:global(.cm-md-hr) {
		margin: 0;
		height: 0;
		border: none;
		border-top: 1px solid var(--border);
	}
</style>
