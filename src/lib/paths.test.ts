import { describe, expect, test } from 'bun:test';
import { kindForPath } from './paths';

describe('kindForPath', () => {
	test('markdown, imagem e pdf continuam iguais', () => {
		expect(kindForPath('C:\\docs\\a.md')).toBe('markdown');
		expect(kindForPath('/x/a.markdown')).toBe('markdown');
		expect(kindForPath('/x/foto.PNG')).toBe('image');
		expect(kindForPath('/x/livro.pdf')).toBe('pdf');
	});

	test('extensões de texto', () => {
		for (const f of ['a.txt', 'a.log', 'a.csv', 'a.json', 'a.yml', 'a.toml', 'a.rs', 'a.ts', 'a.ps1', 'a.cmd', 'x.gitignore']) {
			expect(kindForPath(`/p/${f}`)).toBe('text');
		}
	});

	test('maiúsculas nas extensões', () => {
		expect(kindForPath('C:\\p\\NOTAS.TXT')).toBe('text');
		expect(kindForPath('/p/Main.JSON')).toBe('text');
	});

	test('nomes sem extensão conhecidos', () => {
		for (const f of ['Dockerfile', 'Makefile', '.gitignore', '.editorconfig', '.env', 'LICENSE', 'README']) {
			expect(kindForPath(`/p/${f}`)).toBe('text');
		}
		expect(kindForPath('C:\\p\\Dockerfile')).toBe('text');
	});

	test('desconhecidos', () => {
		expect(kindForPath('/p/a.exe')).toBeNull();
		expect(kindForPath('/p/a.zip')).toBeNull();
		expect(kindForPath('/p/semextensao')).toBeNull();
		expect(kindForPath('/pasta.txt/arquivo')).toBeNull();
	});
});
