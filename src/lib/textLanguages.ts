/**
 * Realce de sintaxe para arquivos de texto (modo `text` do MarkdownView).
 * Tudo carregado sob demanda com `import()` dinâmico, para não pesar o
 * bundle inicial. Sem realce (devolve `null`) para txt/log/csv e afins.
 */
import { LanguageSupport, StreamLanguage } from '@codemirror/language';
import type { StreamParser } from '@codemirror/language';
import { baseName } from './paths';

type Loader = () => Promise<LanguageSupport>;

function legacy<T>(load: () => Promise<T>, pick: (m: T) => StreamParser<unknown>): Loader {
	return () => load().then((m) => new LanguageSupport(StreamLanguage.define(pick(m))));
}

const js = (opts?: { typescript?: boolean; jsx?: boolean }): Loader => () =>
	import('@codemirror/lang-javascript').then((m) => m.javascript(opts));
const html: Loader = () => import('@codemirror/lang-html').then((m) => m.html());
const css: Loader = () => import('@codemirror/lang-css').then((m) => m.css());
const cpp: Loader = () => import('@codemirror/lang-cpp').then((m) => m.cpp());
const shell = legacy(() => import('@codemirror/legacy-modes/mode/shell'), (m) => m.shell);
const properties = legacy(() => import('@codemirror/legacy-modes/mode/properties'), (m) => m.properties);
const dockerfile = legacy(() => import('@codemirror/legacy-modes/mode/dockerfile'), (m) => m.dockerFile);

/** Extensão (minúscula, sem ponto) → carregador da linguagem. */
const BY_EXTENSION: Record<string, Loader> = {
	json: () => import('@codemirror/lang-json').then((m) => m.json()),
	jsonc: () => import('@codemirror/lang-json').then((m) => m.json()),
	json5: () => import('@codemirror/lang-json').then((m) => m.json()),
	yaml: () => import('@codemirror/lang-yaml').then((m) => m.yaml()),
	yml: () => import('@codemirror/lang-yaml').then((m) => m.yaml()),
	xml: () => import('@codemirror/lang-xml').then((m) => m.xml()),
	html,
	htm: html,
	svelte: html,
	vue: html,
	css,
	scss: css,
	js: js(),
	mjs: js(),
	cjs: js(),
	jsx: js({ jsx: true }),
	ts: js({ typescript: true }),
	tsx: js({ typescript: true, jsx: true }),
	py: () => import('@codemirror/lang-python').then((m) => m.python()),
	rs: () => import('@codemirror/lang-rust').then((m) => m.rust()),
	java: () => import('@codemirror/lang-java').then((m) => m.java()),
	php: () => import('@codemirror/lang-php').then((m) => m.php()),
	sql: () => import('@codemirror/lang-sql').then((m) => m.sql()),
	c: cpp,
	h: cpp,
	cpp,
	hpp: cpp,
	cs: legacy(() => import('@codemirror/legacy-modes/mode/clike'), (m) => m.csharp),
	go: legacy(() => import('@codemirror/legacy-modes/mode/go'), (m) => m.go),
	rb: legacy(() => import('@codemirror/legacy-modes/mode/ruby'), (m) => m.ruby),
	lua: legacy(() => import('@codemirror/legacy-modes/mode/lua'), (m) => m.lua),
	toml: legacy(() => import('@codemirror/legacy-modes/mode/toml'), (m) => m.toml),
	sh: shell,
	bash: shell,
	zsh: shell,
	ps1: legacy(() => import('@codemirror/legacy-modes/mode/powershell'), (m) => m.powerShell),
	psm1: legacy(() => import('@codemirror/legacy-modes/mode/powershell'), (m) => m.powerShell),
	ini: properties,
	cfg: properties,
	conf: properties,
	env: properties,
	properties,
	editorconfig: properties,
	gitignore: shell,
	gitattributes: shell,
	dockerfile
};

/** Nome inteiro (minúsculo) de arquivos sem extensão. */
const BY_FILENAME: Record<string, Loader> = {
	dockerfile,
	'.gitignore': shell,
	'.editorconfig': properties,
	'.env': properties
};

/** Carrega a linguagem do arquivo, ou `null` se não houver realce para ele. */
export async function loadTextLanguage(path: string): Promise<LanguageSupport | null> {
	const name = baseName(path).toLowerCase();
	const ext = name.includes('.') ? (name.split('.').pop() ?? '') : '';
	const loader = BY_FILENAME[name] ?? BY_EXTENSION[ext];
	if (!loader) return null;
	try {
		return await loader();
	} catch (e) {
		console.error('Falha ao carregar o realce de sintaxe:', e);
		return null;
	}
}
