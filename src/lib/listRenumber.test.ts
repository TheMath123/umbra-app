/// <reference types="bun" />
import { test, expect } from 'bun:test';
import { EditorState } from '@codemirror/state';
import { markdown } from '@codemirror/lang-markdown';
import { GFM } from '@lezer/markdown';
import { renumberChanges } from './listRenumber';

/** Aplica a edição e depois a renumeração sobre o trecho alterado. */
function edit(doc: string, from: number, to: number, insert: string): string {
	const s0 = EditorState.create({ doc, extensions: [markdown({ extensions: GFM })] });
	const tr = s0.update({ changes: { from, to, insert } });
	const s1 = tr.state;
	const spans: { from: number; to: number }[] = [];
	tr.changes.iterChangedRanges((_a, _b, fb, tb) => spans.push({ from: fb, to: tb }));
	const ch = renumberChanges(s1, spans);
	return s1.update({ changes: ch }).state.doc.toString();
}

test('apagar o marcador do item 3 de 1..5', () => {
	const doc = '1. a\n2. b\n3. c\n4. d\n5. e';
	const from = doc.indexOf('3. c');
	expect(edit(doc, from, from + 3, '')).toBe('1. a\n2. b\nc\n3. d\n4. e');
});

test('inserir item novo no meio desloca os seguintes', () => {
	const doc = '1. a\n2. b\n3. c';
	const at = doc.indexOf('3. c');
	expect(edit(doc, at, at, '3. novo\n')).toBe('1. a\n2. b\n3. novo\n4. c');
});

test('lista começando em 5', () => {
	const doc = '5. a\n6. b\n7. c\n8. d';
	const from = doc.indexOf('7. c');
	expect(edit(doc, from, from + 3, '')).toBe('5. a\n6. b\nc\n7. d');
});

test('delimitador )', () => {
	const doc = '1) a\n2) b\n3) c\n4) d';
	const from = doc.indexOf('2) b');
	expect(edit(doc, from, from + 3, '')).toBe('1) a\nb\n2) c\n3) d');
});

test('aninhada: renumera o nível certo e não o pai', () => {
	const doc = '1. a\n2. b\n   1. x\n   2. y\n   3. z\n3. c';
	const from = doc.indexOf('2. y');
	const out = edit(doc, from, from + 3, '');
	expect(out).toBe('1. a\n2. b\n   1. x\n   y\n   2. z\n3. c');
});

test('1. 1. 1. fica intacta', () => {
	const doc = '1. a\n1. b\n1. c';
	const at = doc.length;
	expect(edit(doc, at, at, 'x')).toBe('1. a\n1. b\n1. cx');
});

test('duas listas separadas por parágrafo: só a alterada muda', () => {
	const doc = '1. a\n2. b\n3. c\n\ntexto\n\n1. x\n3. y\n4. z';
	const from = doc.indexOf('2. b');
	const out = edit(doc, from, from + 3, '');
	expect(out).toBe('1. a\nb\n2. c\n\ntexto\n\n1. x\n3. y\n4. z');
});

test('9 para 10 muda a largura', () => {
	const doc = '8. a\n9. b\n9. c\n10. d';
	// vira 8,9,9,10: o terceiro deve virar 10 e o quarto 11
	const from = doc.indexOf('9. b');
	const out = edit(doc, from + 4, from + 4, '!');
	expect(out).toBe('8. a\n9. b!\n10. c\n11. d');
});

test('sem mudança nas listas: nada é reescrito', () => {
	const doc = '1. a\n3. b\n\ntexto';
	const s = EditorState.create({ doc, extensions: [markdown({ extensions: GFM })] });
	expect(renumberChanges(s, [{ from: doc.length - 2, to: doc.length }])).toEqual([]);
});

test('doc grande: renumera a lista do topo sem depender do resto', () => {
	const doc = '1. a\n2. b\n3. c\n4. d\n\n' + 'texto de enchimento.\n\n'.repeat(25_000);
	const from = doc.indexOf('2. b');
	const out = edit(doc, from, from + 3, '');
	expect(out.slice(0, 16)).toBe('1. a\nb\n2. c\n3. d');
});
