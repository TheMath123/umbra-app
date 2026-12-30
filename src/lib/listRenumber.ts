import { EditorState } from '@codemirror/state';
import type { ChangeSpec, Transaction } from '@codemirror/state';
import { ensureSyntaxTree } from '@codemirror/language';
import type { SyntaxNode } from '@lezer/common';

export interface Span {
	from: number;
	to: number;
}

const MARK_RE = /^(\d+)([.)])$/;
/** Quanto além do trecho editado a árvore de sintaxe precisa estar pronta. */
const LOOKAHEAD_CHARS = 2000;

/** Mudanças que renumeram o OrderedList (só dígitos, só quando diferem). */
function renumberList(state: EditorState, list: SyntaxNode, out: Map<number, ChangeSpec>): void {
	const marks: { from: number; digits: string }[] = [];
	for (let c = list.firstChild; c; c = c.nextSibling) {
		if (c.name !== 'ListItem') continue;
		const mark = c.firstChild;
		if (!mark || mark.name !== 'ListMark') return;
		const m = MARK_RE.exec(state.sliceDoc(mark.from, mark.to));
		if (!m) return;
		marks.push({ from: mark.from, digits: m[1] });
	}
	if (marks.length < 2) return;
	const nums = marks.map((x) => Number(x.digits));
	// estilo "1. 1. 1.": todos iguais, não mexe
	if (nums.every((n) => n === nums[0])) return;
	const start = nums[0];
	marks.forEach((mk, i) => {
		const expected = String(start + i);
		if (expected !== mk.digits) {
			out.set(mk.from, { from: mk.from, to: mk.from + mk.digits.length, insert: expected });
		}
	});
}

/**
 * Devolve as ChangeSpec (relativas ao doc de `state`) que renumeram as listas
 * ordenadas que cruzam `ranges`. Lista vazia se nada muda ou se a árvore não
 * ficou pronta a tempo.
 */
export function renumberChanges(state: EditorState, ranges: Span[]): ChangeSpec[] {
	if (ranges.length === 0) return [];
	const len = state.doc.length;
	// Só garante a árvore até o fim do trecho editado (mais uma folga): analisar o
	// documento inteiro a cada tecla pesa em arquivos grandes. O que da lista
	// passar disso é renumerado só até onde a árvore já cobre.
	const last = ranges.reduce((max, r) => Math.max(max, r.to), 0);
	const upto = Math.min(len, state.doc.lineAt(Math.min(last, len)).to + LOOKAHEAD_CHARS);
	const tree = ensureSyntaxTree(state, upto, 50);
	if (!tree) return [];
	const out = new Map<number, ChangeSpec>();
	const seen = new Set<number>();
	for (const r of ranges) {
		const from = Math.max(0, state.doc.lineAt(Math.min(r.from, len)).from - 1);
		const to = Math.min(len, state.doc.lineAt(Math.min(r.to, len)).to + 1);
		tree.iterate({
			from,
			to,
			enter(node) {
				if (node.name !== 'OrderedList') return;
				if (seen.has(node.from)) return;
				seen.add(node.from);
				renumberList(state, node.node, out);
			}
		});
	}
	return [...out.values()];
}

/** Para o transactionFilter: renumeração após edição do usuário, ou null. */
export function renumberForTransaction(tr: Transaction): ChangeSpec[] | null {
	if (!tr.docChanged) return null;
	if (!(tr.isUserEvent('input') || tr.isUserEvent('delete') || tr.isUserEvent('move'))) return null;
	if (tr.isUserEvent('undo') || tr.isUserEvent('redo')) return null;
	const spans: Span[] = [];
	tr.changes.iterChangedRanges((_fa, _ta, fb, tb) => spans.push({ from: fb, to: tb }));
	const changes = renumberChanges(tr.state, spans);
	return changes.length ? changes : null;
}
