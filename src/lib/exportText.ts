/**
 * Exportação de arquivos de texto (.txt, .json, .ps1…): o conteúdo vira um
 * bloco de código markdown, que reaproveita os conversores de HTML, Word e
 * PDF. Funções puras, sem acesso a disco.
 */
import { baseName, TEXT_EXTENSIONS } from './paths';

/** Extensões sem linguagem de código: o bloco sai sem realce. */
const PLAIN_EXTENSIONS = ['txt', 'text', 'log', 'csv', 'tsv'];

function extensionOf(path: string): string {
	const name = baseName(path).toLowerCase();
	return name.includes('.') ? (name.split('.').pop() ?? '') : '';
}

/** Linguagem do bloco de código pela extensão (ou nome do arquivo), ou ''. */
export function languageForPath(path: string): string {
	const name = baseName(path).toLowerCase();
	if (name === 'dockerfile') return 'dockerfile';
	const ext = extensionOf(path);
	if (!ext || PLAIN_EXTENSIONS.includes(ext)) return '';
	return ext;
}

/** Extensão sugerida para o "Texto puro": mantém a original se for de
 *  texto (`.json` continua `.json`); senão usa `txt`. */
export function plainTextExtension(path: string): string {
	const ext = extensionOf(path);
	return ext && TEXT_EXTENSIONS.includes(ext) ? ext : 'txt';
}

/** Monta um markdown com o conteúdo dentro de uma cerca de crases mais longa
 *  que qualquer sequência de crases do próprio conteúdo. */
export function textToMarkdownCodeBlock(content: string, path: string): string {
	let longest = 0;
	for (const run of content.match(/`+/g) ?? []) longest = Math.max(longest, run.length);
	const fence = '`'.repeat(Math.max(3, longest + 1));
	return `${fence}${languageForPath(path)}\n${content}\n${fence}`;
}
