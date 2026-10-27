/// <reference types="bun" />
import { test, expect } from 'bun:test';
import { detectEol, applyEol } from './eol';

test('detectEol: LF puro', () => {
	expect(detectEol('a\nb\nc')).toBe('lf');
});

test('detectEol: CRLF puro', () => {
	expect(detectEol('a\r\nb\r\nc')).toBe('crlf');
});

test('detectEol: misto vence o majoritário', () => {
	expect(detectEol('a\r\nb\r\nc\nd')).toBe('crlf');
	expect(detectEol('a\nb\nc\r\nd')).toBe('lf');
});

test('detectEol: empate cai em LF', () => {
	expect(detectEol('a\r\nb\nc')).toBe('lf');
});

test('detectEol: vazio, sem quebra e \\r solto', () => {
	expect(detectEol('')).toBe('lf');
	expect(detectEol('sem quebra')).toBe('lf');
	expect(detectEol('a\rb\rc')).toBe('lf');
});

test('detectEol: BOM + CRLF', () => {
	expect(detectEol('﻿a\r\nb\r\n')).toBe('crlf');
});

test('applyEol: lf devolve como está', () => {
	expect(applyEol('a\nb', 'lf')).toBe('a\nb');
	expect(applyEol('', 'lf')).toBe('');
});

test('applyEol: crlf converte \\n e não duplica \\r', () => {
	expect(applyEol('a\nb\n', 'crlf')).toBe('a\r\nb\r\n');
	expect(applyEol('a\r\nb\nc', 'crlf')).toBe('a\r\nb\r\nc');
});

test('applyEol: vazio e sem quebra', () => {
	expect(applyEol('', 'crlf')).toBe('');
	expect(applyEol('sem quebra', 'crlf')).toBe('sem quebra');
});

test('applyEol: preserva BOM e \\r isolado', () => {
	expect(applyEol('﻿a\nb', 'crlf')).toBe('﻿a\r\nb');
	expect(applyEol('a\rb\nc', 'crlf')).toBe('a\rb\r\nc');
});

test('applyEol: idempotente', () => {
	const once = applyEol('﻿a\n\nb\r\nc', 'crlf');
	expect(applyEol(once, 'crlf')).toBe(once);
	expect(applyEol(once, 'crlf')).not.toContain('\r\r');
});
