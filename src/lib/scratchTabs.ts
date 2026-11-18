/**
 * Persistência das abas "sem título" — arquivos ainda não salvos em disco.
 * O conteúdo fica só no localStorage (nunca vira arquivo de verdade) até a
 * pessoa escolher "Salvar como...". Fechar a aba sem salvar apaga a entrada
 * daqui pra sempre; enquanto ela ficar aberta, sobrevive a fechar e reabrir
 * o app inteiro.
 */

export interface ScratchTab {
	/** Mesmo valor usado como `Tab.path` — só um identificador, nunca um
	 *  caminho real no disco. */
	id: string;
	content: string;
}

const STORAGE_KEY = 'umbra.scratchTabs';

/** Ids que ESTA janela já possuiu (inclusive os fechados). Só eles são
 *  regravados por ela: o que outras janelas guardaram fica intacto. */
const ownedIds = new Set<string>();

/** Lê tudo o que está guardado, sem reivindicar nada. */
function readScratchTabs(): ScratchTab[] {
	try {
		const raw = localStorage.getItem(STORAGE_KEY);
		if (!raw) return [];
		const parsed = JSON.parse(raw);
		if (!Array.isArray(parsed)) return [];
		return parsed.filter(
			(t): t is ScratchTab => typeof t?.id === 'string' && typeof t?.content === 'string'
		);
	} catch {
		return [];
	}
}

/** Chamada na restauração (janela principal): as abas lidas passam a ser
 *  desta janela, então fechá-las as remove do armazenamento. */
export function loadScratchTabs(): ScratchTab[] {
	const all = readScratchTabs();
	for (const t of all) ownedIds.add(t.id);
	return all;
}

export function persistScratchTabs(tabs: ScratchTab[]) {
	try {
		for (const t of tabs) ownedIds.add(t.id);
		const others = readScratchTabs().filter((t) => !ownedIds.has(t.id));
		localStorage.setItem(STORAGE_KEY, JSON.stringify([...others, ...tabs]));
	} catch {
		// não é crítico persistir — a sessão atual continua funcionando.
	}
}

export function nextUntitledId(): string {
	return `untitled:${Date.now()}-${Math.floor(Math.random() * 1000)}`;
}
