/** Formato de quebra de linha de um arquivo. */
export type Eol = 'lf' | 'crlf';

/**
 * Detecta o EOL dominante do texto original (como veio do disco).
 *
 * Regra para arquivos mistos: vence o formato mais frequente; empate (ou
 * nenhuma quebra) cai em LF. Motivo: gravar tudo no formato majoritário
 * gera o menor ruído de diff no git, e sem quebras não há o que preservar.
 * Um `\r` solto (sem `\n`) não conta como quebra aqui.
 */
export function detectEol(text: string): Eol {
	let crlf = 0;
	let lf = 0;
	for (let i = text.indexOf('\n'); i !== -1; i = text.indexOf('\n', i + 1)) {
		if (i > 0 && text.charCodeAt(i - 1) === 13) crlf++;
		else lf++;
	}
	return crlf > lf ? 'crlf' : 'lf';
}

/**
 * Converte as quebras do texto para o EOL pedido, na hora de gravar.
 * - 'lf': devolve o texto como está (o CodeMirror já entrega só `\n`).
 * - 'crlf': todo `\n` vira `\r\n`, sem duplicar quem já era `\r\n`.
 * O BOM (﻿) e qualquer `\r` isolado passam intactos. Idempotente.
 */
export function applyEol(text: string, eol: Eol): string {
	if (eol === 'lf') return text;
	return text.replace(/\r?\n/g, '\r\n');
}
