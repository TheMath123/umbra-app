/// <reference types="bun" />
import { describe, expect, test } from 'bun:test';
import { languageForPath, plainTextExtension, textToMarkdownCodeBlock } from './exportText';

describe('textToMarkdownCodeBlock', () => {
	test('conteúdo sem crases usa cerca de três', () => {
		expect(textToMarkdownCodeBlock('olá\nmundo', 'C:\\a\\nota.txt')).toBe('```\nolá\nmundo\n```');
	});

	test('conteúdo com três crases usa cerca de quatro', () => {
		const out = textToMarkdownCodeBlock('a ``` b', 'x.txt');
		expect(out).toBe('````\na ``` b\n````');
	});

	test('conteúdo com quatro crases usa cerca de cinco', () => {
		const out = textToMarkdownCodeBlock('a ```` b', 'x.txt');
		expect(out).toBe('`````\na ```` b\n`````');
	});

	test('uma ou duas crases mantêm a cerca de três', () => {
		expect(textToMarkdownCodeBlock('`a` ``b``', 'x.txt')).toBe('```\n`a` ``b``\n```');
	});

	test('linguagem pela extensão', () => {
		expect(textToMarkdownCodeBlock('{}', 'dados.json')).toBe('```json\n{}\n```');
		expect(textToMarkdownCodeBlock('ls', 'run.ps1')).toBe('```ps1\nls\n```');
		expect(textToMarkdownCodeBlock('oi', 'nota.txt')).toBe('```\noi\n```');
	});

	test('conteúdo vazio', () => {
		expect(textToMarkdownCodeBlock('', 'a.txt')).toBe('```\n\n```');
	});

	test('quebra final preservada', () => {
		expect(textToMarkdownCodeBlock('linha\n', 'a.txt')).toBe('```\nlinha\n\n```');
	});
});

describe('languageForPath', () => {
	test('txt e log sem linguagem; dockerfile pelo nome', () => {
		expect(languageForPath('a.txt')).toBe('');
		expect(languageForPath('a.LOG')).toBe('');
		expect(languageForPath('C:\\x\\Dockerfile')).toBe('dockerfile');
		expect(languageForPath('Makefile')).toBe('');
	});
});

describe('plainTextExtension', () => {
	test('mantém extensão de texto, senão txt', () => {
		expect(plainTextExtension('a.json')).toBe('json');
		expect(plainTextExtension('a.md')).toBe('txt');
		expect(plainTextExtension('Makefile')).toBe('txt');
	});
});
