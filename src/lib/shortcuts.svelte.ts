export type CommandId =
	| 'toggleHelp'
	| 'toggleSidebar'
	| 'zoomIn'
	| 'zoomOut'
	| 'zoomReset'
	| 'nextTab'
	| 'prevTab'
	| 'closeTab'
	| 'saveAs'
	| 'newTab'
	| 'newWindow'
	// Comandos do editor (multi-cursor) — tratados dentro do CodeMirror, não no handler global.
	| 'selectNextOccurrence'
	| 'selectAllOccurrences'
	| 'undoSelection'
	| 'addCursorAbove'
	| 'addCursorBelow'
	| 'selectLine';

export interface ShortcutDef {
	id: CommandId;
	/** Chave de tradução (não o texto em si — ver `i18n.svelte.ts`). */
	labelKey: string;
	default: string;
}

/** Ordem em que aparecem no modal de configuração. */
export const SHORTCUT_DEFS: ShortcutDef[] = [
	{ id: 'toggleHelp', labelKey: 'shortcuts.cmd.toggleHelp', default: '?' },
	{ id: 'toggleSidebar', labelKey: 'shortcuts.cmd.toggleSidebar', default: 'Ctrl+\\' },
	{ id: 'nextTab', labelKey: 'shortcuts.cmd.nextTab', default: 'Ctrl+Tab' },
	{ id: 'prevTab', labelKey: 'shortcuts.cmd.prevTab', default: 'Ctrl+Shift+Tab' },
	{ id: 'closeTab', labelKey: 'shortcuts.cmd.closeTab', default: 'Ctrl+W' },
	{ id: 'newTab', labelKey: 'shortcuts.cmd.newTab', default: 'Ctrl+N' },
	{ id: 'newWindow', labelKey: 'shortcuts.cmd.newWindow', default: 'Ctrl+Shift+N' },
	{ id: 'saveAs', labelKey: 'shortcuts.cmd.saveAs', default: 'Ctrl+S' },
	{ id: 'zoomIn', labelKey: 'shortcuts.cmd.zoomIn', default: 'Ctrl+=' },
	{ id: 'zoomOut', labelKey: 'shortcuts.cmd.zoomOut', default: 'Ctrl+-' },
	{ id: 'zoomReset', labelKey: 'shortcuts.cmd.zoomReset', default: 'Ctrl+0' },
	{ id: 'selectNextOccurrence', labelKey: 'shortcuts.cmd.selectNextOccurrence', default: 'Ctrl+D' },
	{ id: 'selectAllOccurrences', labelKey: 'shortcuts.cmd.selectAllOccurrences', default: 'Ctrl+Shift+L' },
	{ id: 'undoSelection', labelKey: 'shortcuts.cmd.undoSelection', default: 'Ctrl+U' },
	{ id: 'addCursorAbove', labelKey: 'shortcuts.cmd.addCursorAbove', default: 'Ctrl+Alt+ArrowUp' },
	{ id: 'addCursorBelow', labelKey: 'shortcuts.cmd.addCursorBelow', default: 'Ctrl+Alt+ArrowDown' },
	{ id: 'selectLine', labelKey: 'shortcuts.cmd.selectLine', default: 'Ctrl+L' }
];

/** Atalhos fixos do app/editor (não personalizáveis) — só para o gravador de
 *  atalhos avisar conflito de verdade. Mantenha em sincronia com o keymap do
 *  MarkdownView e com o handleKeydown de +page.svelte. */
export const FIXED_SHORTCUTS: { keys: string; labelKey: string }[] = [
	{ keys: 'Ctrl+B', labelKey: 'shortcuts.fixed.bold' },
	{ keys: 'Ctrl+I', labelKey: 'shortcuts.fixed.italic' },
	{ keys: 'Ctrl+K', labelKey: 'shortcuts.fixed.link' },
	...Array.from({ length: 9 }, (_, i) => ({ keys: `Ctrl+${i + 1}`, labelKey: 'shortcuts.fixed.tabNumber' })),
	{ keys: 'Ctrl+Backspace', labelKey: 'shortcuts.fixed.deleteWord' },
	{ keys: 'Ctrl+Delete', labelKey: 'shortcuts.fixed.deleteWord' },
	{ keys: 'Ctrl+Z', labelKey: 'shortcuts.fixed.undoRedo' },
	{ keys: 'Ctrl+Y', labelKey: 'shortcuts.fixed.undoRedo' },
	{ keys: 'Ctrl+Shift+Z', labelKey: 'shortcuts.fixed.undoRedo' },
	{ keys: 'Ctrl+A', labelKey: 'shortcuts.fixed.clipboard' },
	{ keys: 'Ctrl+C', labelKey: 'shortcuts.fixed.clipboard' },
	{ keys: 'Ctrl+V', labelKey: 'shortcuts.fixed.clipboard' },
	{ keys: 'Ctrl+X', labelKey: 'shortcuts.fixed.clipboard' },
	{ keys: 'Alt+ArrowUp', labelKey: 'shortcuts.fixed.moveLine' },
	{ keys: 'Alt+ArrowDown', labelKey: 'shortcuts.fixed.moveLine' },
	{ keys: 'Escape', labelKey: 'shortcuts.fixed.escape' }
];

const DEFAULT_SHORTCUTS = Object.fromEntries(SHORTCUT_DEFS.map((d) => [d.id, d.default])) as Record<
	CommandId,
	string
>;

const STORAGE_KEY = 'umbra.shortcuts';

function load(): Record<CommandId, string> {
	try {
		const raw = localStorage.getItem(STORAGE_KEY);
		if (raw) return { ...DEFAULT_SHORTCUTS, ...JSON.parse(raw) };
	} catch {
		// localStorage indisponível ou dado corrompido — segue com os padrões.
	}
	return { ...DEFAULT_SHORTCUTS };
}

export const shortcuts = $state<Record<CommandId, string>>(load());

/** true enquanto o modal de atalhos espera o usuário pressionar uma
 *  combinação — o handler global de teclado do app deve ignorar tudo
 *  nesse meio-tempo, para não disparar a ação antiga enquanto o usuário
 *  tenta gravar uma nova. */
export const recordingState = $state({ active: false });

export function persistShortcuts() {
	try {
		localStorage.setItem(STORAGE_KEY, JSON.stringify(shortcuts));
	} catch {
		// não é crítico persistir — a sessão atual continua funcionando.
	}
}

export function resetShortcuts() {
	Object.assign(shortcuts, DEFAULT_SHORTCUTS);
	persistShortcuts();
}

export function resetShortcut(id: CommandId) {
	const def = SHORTCUT_DEFS.find((d) => d.id === id);
	if (def) {
		shortcuts[id] = def.default;
		persistShortcuts();
	}
}

/** Normaliza um KeyboardEvent para a mesma representação usada nos atalhos
 *  configurados (ex.: "Ctrl+B", "Ctrl+Shift+Tab", "?"). Modificadores só
 *  entram explicitamente quando mudam o significado do atalho — Shift não
 *  é listado para teclas como "?" ou "+", que já resultam do próprio Shift
 *  no layout do teclado. */
export function eventToShortcutString(e: KeyboardEvent): string {
	const parts: string[] = [];
	if (e.ctrlKey || e.metaKey) parts.push('Ctrl');
	const key = e.key;
	const isPlainSymbol = key.length === 1 && !/[a-zA-Z0-9]/.test(key);
	if (e.shiftKey && !isPlainSymbol) parts.push('Shift');
	if (e.altKey) parts.push('Alt');

	let keyLabel = key;
	if (key === ' ') keyLabel = 'Space';
	else if (key.length === 1) keyLabel = key.toUpperCase();

	parts.push(keyLabel);
	return parts.join('+');
}

export function matchesShortcut(e: KeyboardEvent, id: CommandId): boolean {
	return eventToShortcutString(e) === shortcuts[id];
}
