/**
 * Lógica pura do live preview em documentos grandes: a janela de texto que
 * recebe decorações e o resumo de URIs `data:` (imagens embutidas).
 */
import type { Text } from '@codemirror/state';

/** Acima disso o preview só decora uma janela em torno do trecho visível. */
export const LARGE_DOC_CHARS = 300_000;
/** Folga antes e depois do viewport ao montar a janela. */
export const WINDOW_PAD = 50_000;
/** Quando o viewport chega a essa distância da borda, a janela anda. */
export const WINDOW_MARGIN = 10_000;
/** Janela que cresceu além disso (ex.: colagem enorme) é refeita. */
export const MAX_WINDOW_CHARS = 500_000;

/** URIs `data:` maiores que isso viram um chip no editor. */
export const DATA_URI_CHIP_CHARS = 512;

export type PreviewWindow = { from: number; to: number };

/** Recorta em [0, doc.length] e alinha a início/fim de linha. */
function alignToLines(doc: Text, from: number, to: number): PreviewWindow {
	return {
		from: doc.lineAt(Math.max(0, Math.min(from, doc.length))).from,
		to: doc.lineAt(Math.max(0, Math.min(to, doc.length))).to
	};
}

/** Janela ao redor de um viewport. */
export function windowAround(doc: Text, viewport: PreviewWindow): PreviewWindow {
	return alignToLines(doc, viewport.from - WINDOW_PAD, viewport.to + WINDOW_PAD);
}

/** Janela sem viewport conhecido (ex.: na criação): em torno do cursor, o que
 *  no início do documento dá ~100 mil caracteres a partir do topo. */
export function windowAtCursor(doc: Text, head: number): PreviewWindow {
	const from = Math.max(0, head - WINDOW_PAD);
	return alignToLines(doc, from, from + 2 * WINDOW_PAD);
}

/** O viewport saiu (ou está quase saindo) da janela decorada? */
export function needsNewWindow(win: PreviewWindow, viewport: PreviewWindow, docLength: number): boolean {
	return (
		viewport.from < Math.min(docLength, win.from > 0 ? win.from + WINDOW_MARGIN : 0) ||
		viewport.to > (win.to < docLength ? win.to - WINDOW_MARGIN : docLength)
	);
}

/** Tamanho aproximado, em bytes, do conteúdo de uma URI `data:`. `head` é o
 *  começo da URI (até a vírgula) e `length` o comprimento total dela. */
export function dataUriBytes(head: string, length: number): number {
	const comma = head.indexOf(',');
	const payload = length - (comma + 1);
	return comma >= 0 && /;base64$/i.test(head.slice(0, comma)) ? Math.floor((payload * 3) / 4) : payload;
}

export function formatBytes(bytes: number, locale: string): string {
	const mb = bytes >= 1024 * 1024;
	const value = mb ? bytes / (1024 * 1024) : bytes / 1024;
	const text = new Intl.NumberFormat(locale, { maximumFractionDigits: 1 }).format(value);
	return `${text} ${mb ? 'MB' : 'KB'}`;
}
