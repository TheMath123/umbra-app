import { describe, expect, test } from 'bun:test';
import { Text } from '@codemirror/state';
import {
	WINDOW_PAD,
	dataUriBytes,
	formatBytes,
	needsNewWindow,
	windowAround,
	windowAtCursor
} from './previewWindow';

// 10 000 linhas de 100 caracteres (99 + quebra).
const doc = Text.of(Array.from({ length: 10_000 }, () => 'x'.repeat(99)));

describe('janela do preview', () => {
	test('na criação começa no topo e alinha a linhas', () => {
		const win = windowAtCursor(doc, 0);
		expect(win.from).toBe(0);
		expect(win.to).toBe(doc.lineAt(2 * WINDOW_PAD).to);
	});

	test('ao redor do viewport, sem passar dos limites', () => {
		const win = windowAround(doc, { from: 500_000, to: 503_000 });
		expect(win.from).toBe(doc.lineAt(500_000 - WINDOW_PAD).from);
		expect(win.to).toBe(doc.lineAt(503_000 + WINDOW_PAD).to);
		expect(windowAround(doc, { from: doc.length - 10, to: doc.length }).to).toBe(doc.length);
	});

	test('a janela recém-criada não pede outra (sem laço)', () => {
		for (const from of [0, 5_000, 500_000, doc.length - 3_000]) {
			const viewport = { from, to: from + 3_000 };
			expect(needsNewWindow(windowAround(doc, viewport), viewport, doc.length)).toBe(false);
		}
	});

	test('pede outra ao chegar perto da borda', () => {
		const win = { from: 100_000, to: 200_000 };
		expect(needsNewWindow(win, { from: 105_000, to: 108_000 }, doc.length)).toBe(true);
		expect(needsNewWindow(win, { from: 195_000, to: 198_000 }, doc.length)).toBe(true);
		expect(needsNewWindow(win, { from: 150_000, to: 153_000 }, doc.length)).toBe(false);
	});

	test('nas pontas do documento não há borda a alcançar', () => {
		expect(needsNewWindow({ from: 0, to: doc.length }, { from: 0, to: doc.length }, doc.length)).toBe(false);
	});
});

describe('URI data:', () => {
	test('base64 decodifica para 3/4 do payload', () => {
		const head = 'data:image/png;base64,';
		expect(dataUriBytes(head, head.length + 4000)).toBe(3000);
	});

	test('sem base64 conta o texto', () => {
		const head = 'data:image/svg+xml,';
		expect(dataUriBytes(head, head.length + 4000)).toBe(4000);
	});

	test('formata no locale', () => {
		expect(formatBytes(2_411_725, 'pt-BR')).toBe('2,3 MB');
		expect(formatBytes(1536, 'en')).toBe('1.5 KB');
	});
});
