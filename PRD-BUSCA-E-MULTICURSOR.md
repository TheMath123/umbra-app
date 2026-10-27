# PRD — Busca, substituição e multi-cursor (Umbra)

Status: **proposta, aguardando aprovação** · Data: 2026-10-26
Alvo: app atual (Tauri 2 + Svelte 5 + CodeMirror 6). A seção 11 trata da portabilidade para o `umbra-core` do protótipo nativo.
Base da análise: leitura do código (`MarkdownView.svelte`, `shortcuts.svelte.ts`, `+page.svelte`, `lib.rs`), código-fonte do Zed e do CodeMirror via `gh`, e documentação do Sublime/VS Code. Marcação: **[FATO]** verificado no código/fonte; **[DOC]** vem de documentação/conhecimento prévio; **[HIP]** hipótese a validar na implementação.

---

## 1. Objetivo

Dar ao Umbra o conjunto de ferramentas de edição que quem vem de Sublime/VS Code/Zed espera, sem trair os princípios do produto (leve, teclado primeiro, arquivo em disco é a fonte da verdade):

1. **Seleção por ocorrência:** `Ctrl+D` (Sublime) e família.
2. **Multi-cursor / multisseleção:** editar várias ocorrências ao mesmo tempo.
3. **Buscar e substituir no arquivo:** `Ctrl+F`, `Ctrl+H`.
4. **Buscar e substituir na pasta aberta:** `Ctrl+Shift+F` (estilo Zed "Project Search"/VS Code).

Caso de uso real que guia as decisões: pasta de campanha de RPG exportada do Notion (dezenas a centenas de `.md`, nomes com hash, links URL-encoded), texto em português com muita acentuação, onde renomear um personagem/termo em todos os arquivos é uma tarefa frequente.

## 2. Não-objetivos (v1)

- Multibuffer editável do Zed (resultados editáveis no próprio painel). **[FATO]** o Zed faz isso, mas não é replicável de forma barata com CM6; v1 usa lista de resultados + abrir no ponto.
- Busca semântica/indexada, busca em PDF e em imagens, busca dentro de arquivos binários.
- Ignorar diacríticos (`acao` casando `ação`): fica para a Fase 4, só para busca literal.
- Sincronização com alterações externas em tempo real (não há file watcher hoje **[FATO]**).

## 3. Estado atual (o que a análise encontrou)

| Tema | Achado | Implicação |
|---|---|---|
| Editor | `createEditor` (`MarkdownView.svelte:1051-1098`) tem history, um keymap, markdown, `livePreviewField`, compartments; **sem** `allowMultipleSelections`, `drawSelection`, `rectangularSelection` ou search **[FATO]** | Multi-cursor exige habilitar essas extensões e estilizar `.cm-cursor`, `.cm-selectionBackground`, `.cm-searchMatch` |
| `@codemirror/search` | Só dependência transitiva (`package-lock.json:278`, v6.7.2); `node_modules` não existe nesta máquina **[FATO]** | Declarar `^6.7.2` no `package.json`; exige `npm install` feito pelo operador |
| Live preview | Tabela vira widget HTML só quando nenhuma seleção a toca (`:525`); marcadores escondidos fora do cursor; `overlaps` (`:204`) já considera todas as ranges **[FATO]** | Matches dentro de tabela/imagem/marcador escondido ficam invisíveis até o nó ser "revelado"; custo O(nós × ranges) com muitos cursores |
| Handlers customizados | `mdDeleteWord` (`:826`) e `tableEnter` (`:947`) desistem com mais de uma seleção e caem no padrão do CM, que desbalanceia `**` e parte linha de tabela **[FATO]**; `smartHome`, `toggleWrap`, `insertLink`, `computeStats` funcionam; `pageMove` aproximado | Adaptar os dois primeiros para N seleções |
| Ctrl+clique | Ctrl+clique abre link (DESIGN.md:214) e é o gatilho padrão do CM para adicionar cursor **[FATO]** | Cursor extra por `Alt+clique` (`clickAddsSelectionRange`) |
| Atalhos | `CommandId` é união fechada (`shortcuts.svelte.ts:1-10`); `matchesShortcut` compara strings; **sem suporte a acordes** (`Ctrl+K Ctrl+D`); `conflictFor` só conhece `SHORTCUT_DEFS` **[FATO]** | Novos comandos entram em `SHORTCUT_DEFS` + i18n + `handleKeydown`; conflito com atalhos fixos do CM/app não é detectado hoje |
| Teclado global | `+page.svelte:472` retorna sem Ctrl/Meta, então `F3` precisa ser tratado antes; `defaultPrevented` do CM vence o handler global (`:455`) **[FATO]** | Registrar os atalhos do editor via `domEventHandlers.keydown` + `matchesShortcut` |
| Abas/autosave | `MarkdownView` lê `content` só na criação (`:1109`); autosave de 500 ms grava o documento inteiro (`:1006`); não há flag "sujo", nem handle de `MarkdownView` em `+page` (só `imageViewRefs`, `:87`); caminhos comparados como string literal (`:154`) **[FATO]** | **Nunca gravar em disco por baixo de um editor aberto** (a próxima tecla sobrescreveria a substituição); normalizar caminhos |
| Backend | Comandos Rust são `fn` síncronas; sem `regex`, `ignore`, `walkdir`, `notify` no `Cargo.toml` **[FATO]**; árvore em `build_tree` (`lib.rs:63`) com `IGNORED_DIRS` | Precisa de comando `async` de busca (streaming + cancelamento) e de substituição com gravação atômica |
| Testes | Nenhuma suíte no app; só `svelte-check` **[FATO]** | Ver seção 10 |

## 4. Escopo por fase

### Fase 1 — Multi-cursor e seleção por ocorrência (só CodeMirror, sem backend)

| Comando | Atalho padrão | Origem | Observações |
|---|---|---|---|
| Selecionar próxima ocorrência | `Ctrl+D` | CM `selectNextOccurrence` **[FATO]** | 1º press sem seleção = palavra sob o cursor; seleção parcial = substring; wrap-around; palavra inteira só se a seleção original é uma palavra |
| Selecionar todas as ocorrências | `Ctrl+Shift+L` | CM `selectSelectionMatches` | Zed também usa `Ctrl+F2` **[FATO]** |
| Pular ocorrência | `Ctrl+K Ctrl+D` | Zed/VS Code | **Exige suporte a acorde** no sistema de atalhos; alternativa se adiado: `Ctrl+Alt+D` |
| Desfazer última seleção | `Ctrl+U` | CM `undoSelection` (no `historyKeymap`) **[FATO]** | Conferir conflito com atalhos do app |
| Cursor acima/abaixo | `Ctrl+Alt+↑/↓` | CM `addCursorAbove/Below` | `Alt+↑/↓` (mover linha) **não** pode ser tomado |
| Cursor extra com mouse | `Alt+clique` | `clickAddsSelectionRange` | Mantém `Ctrl+clique` = abrir link |
| Seleção em coluna | `Alt+Shift+arrastar` | `rectangularSelection` + `crosshairCursor` | Baixa prioridade |
| Voltar a um cursor | `Esc` | CM `simplifySelection` | `Esc` não é personalizável (gravador de atalhos o usa) **[FATO]** |
| Selecionar linha | `Ctrl+L` | CM `selectLine` | Conferir conflito |

Requisitos de implementação:
- `EditorState.allowMultipleSelections.of(true)` e `drawSelection()`; CSS de tema para cursor/seleção/`cm-searchMatch` usando os 9 tokens de cor do tema (sem cor nova).
- `highlightSelectionMatches` para realçar a palavra selecionada nas demais ocorrências (discreto).
- **Definição de palavra** consciente de Unicode: letra, número, marca combinante e `_` (`\p{L}\p{N}\p{M}_`). Garantir que `ação`, `João`, `coração` sejam uma palavra só **[HIP: o `wordChars` padrão do CM pode precisar de ajuste; validar]**.
- `mdDeleteWord` e `tableEnter` passam a operar por seleção (cada range tratada isoladamente, numa única transação), em vez de desistir.
- Digitação, tecla morta (`´`+`a`) e undo com N cursores: um único passo de undo por ação; composição aplicada a todos no commit. Validar manualmente com teclado ABNT2.
- Colar com N cursores: se o texto tem exatamente N linhas, distribui uma por cursor; senão cola o texto inteiro em cada um (comportamento VS Code/CM).
- Live preview: reconstrução limitada ao necessário; se perfil mostrar lentidão com muitos cursores (>200), limitar a reconstrução à viewport.

### Fase 2 — Buscar e substituir no arquivo (`Ctrl+F`, `Ctrl+H`)

Painel **próprio** (não o painel padrão do CM), flutuante dentro de `.view` e fora do `.doc-host` com zoom **[FATO: padrão sugerido pela análise]**, via `search({ createPanel })` ou `SearchQuery` + estado próprio.

- Campos: buscar, substituir (colapsável; `Ctrl+H` abre já expandido); toggles **Aa** (maiúsc/minúsc), **palavra inteira**, **.\*** (regex); contador "3 de 12"; anterior/próximo (`Enter`, `Shift+Enter`, `F3`, `Shift+F3`); substituir um / todos; "buscar na seleção"; fechar com `Esc` devolvendo o foco ao editor na posição do último match.
- Abrir com texto selecionado preenche o campo de busca (comportamento padrão dos editores); sem seleção, usa a palavra sob o cursor ou o último termo.
- Realce de **todas** as ocorrências visíveis (`cm-searchMatch`, a atual com destaque forte); contador atualiza de forma incremental e é limitado (ex.: "999+") em documentos enormes.
- Substituição com `$1`/`$&`; `replaceAll` numa **única transação** (um passo de undo) **[HIP: confirmar na versão instalada]**.
- Histórico dos últimos termos (setas ↑/↓ no campo) — pode ficar para a Fase 4.
- **Match em trecho escondido pelo live preview** (marcador `**`, destino `](url)`, tabela renderizada, imagem): ao navegar para o match, o editor posiciona a seleção sobre ele, o que revela a sintaxe do nó (regra "sintaxe crua só no nó do cursor"). Matches dentro de tabela renderizada **contam** no total.
- **Regex e palavra inteira em Unicode:** em JS, `\b` e `\w` são ASCII-only, mesmo com a flag `u` (`\bação\b` falha) **[DOC/INF]**. A opção "palavra inteira" não pode depender de `\b`; usar teste de borda por classe Unicode (`\p{L}\p{N}\p{M}_`). Validar na implementação o que o `SearchQuery` aceita (`wholeWord`, `literal`).
- Regex inválido: borda do campo em `danger` + mensagem curta, nunca exceção.
- Acessibilidade: `role="search"`, `aria-live` no contador, foco visível, tudo operável por teclado (requisito do produto).

### Fase 3 — Busca e substituição global na pasta (`Ctrl+Shift+F`)

**UI.** Painel na barra lateral (aba "Busca" ao lado da árvore) com os mesmos campos e toggles da Fase 2, mais **incluir** e **excluir** (globs), resultados agrupados por arquivo (contagem por arquivo e total), cada resultado com uma linha de contexto e o trecho destacado. `Enter` abre o resultado na posição exata (seleciona o match no editor); `↑/↓` navega; `Ctrl+Shift+H` abre com substituição expandida.

**Backend (Rust).** Novos comandos, todos `async`:

- `search_workspace(root, opts, search_id, on_event: Channel<SearchEvent>)`:
  - percorre com a crate `ignore` (`WalkBuilder`, `require_git(false)`), respeitando as mesmas exclusões do `build_tree` (`IGNORED_DIRS`, pastas ocultas) e apenas `.md`/`.markdown` na v1;
  - casa linha a linha com `grep-searcher` + `grep-regex` (ou `regex`/`fancy-regex`), com detecção de binário, `--crlf`, teto de tamanho de arquivo e teto de matches (ex.: 10.000, com aviso "resultados truncados");
  - emite **lotes** de resultados por `tauri::ipc::Channel` com `search_id`; o frontend descarta lotes de buscas antigas;
  - cancelável por `AtomicBool` (`cancel_search(search_id)`); nova digitação cancela a anterior (debounce ~200 ms).
- Offsets enviados em **linha + coluna em UTF-16** (unidade do CM/JS), nunca bytes UTF-8 **[FATO: recomendação da pesquisa]**.
- `replace_in_files(...)`: só para arquivos **fechados**; ver regras abaixo.

**Dialeto de regex.** VS Code usa ripgrep no global e JS no editor; o Zed usa `fancy_regex` nos dois **[FATO]**. Decisão proposta: backend com **`fancy-regex`** (suporta lookaround e backreference, o que reduz a diferença com o JS), `\b`/`\w` com semântica Unicode, e a mesma sintaxe de substituição (`$1`, `${nome}`) normalizada nos dois lados (atenção: `$1abc` é ambíguo em Rust). A UI avisa quando um padrão é aceito por um motor e rejeitado pelo outro. Diferença residual aceita e documentada.

**Regras de segurança dos dados (inegociáveis).**
1. **Nunca gravar em disco por baixo de um editor aberto.** Arquivos abertos em aba são substituídos **pelo editor** (`view.dispatch`), com undo normal; o autosave existente grava depois.
2. **Antes de buscar**, o frontend força o *flush* do autosave pendente (500 ms) de todas as abas, para que o disco reflita o que está nas abas. Assim um único motor (Rust) busca tudo, sem divergência de dialeto entre abertos e fechados.
3. **Abas sem título** (`untitled`, só em `localStorage`) ficam **fora** da busca global na v1 (documentado na UI com uma linha discreta).
4. **Substituição em arquivo aberto:** o backend devolve, para cada match, o texto já expandido (com grupos de captura); o frontend só aplica a mudança se o trecho atual do documento ainda for igual ao texto original do match (guarda contra edição entre a busca e a substituição); caso contrário, pula e reporta.
5. **Substituição em arquivo fechado:** o frontend envia a lista de matches esperados + `mtime`/hash lido na busca; o backend recusa o arquivo se mudou (`mtime` diferente) e grava por **arquivo temporário + rename** atômico. Preserva EOL (CRLF/LF) e BOM; **nunca** `from_utf8_lossy` ao gravar; arquivo não-UTF-8 é pulado com aviso.
6. **Confirmação:** "Substituir tudo" na pasta mostra "N ocorrências em M arquivos" e pede confirmação; antes, o painel permite revisar/desmarcar resultados individuais ou por arquivo. Substituição em arquivo fechado **não tem undo do editor**: a confirmação avisa isso; a lixeira/Git é a rede de segurança (alternativa a avaliar: backup `.bak` opcional).
7. Mesmo arquivo aberto em **outra janela** (aba destacada) não é detectado (sem watcher): tratar como aberto e avisar na confirmação quando houver mais de uma janela **[HIP]**.
8. Comparação de caminhos normalizada (separador `\` vs `/`, caixa no Windows) antes de decidir se o arquivo está "aberto".
9. Nomes e links URL-encoded (Notion) **não** são decodificados no conteúdo pesquisado; a busca é sobre o texto como está no arquivo.

### Fase 4 — Refinos

Acorde `Ctrl+K Ctrl+D` (se adiado), histórico de buscas, "ignorar acentos" para busca literal (unificação NFC/NFD + mapa de offsets), preservar caixa na substituição, `.txt`/outros tipos como opção, busca em abas sem título, substituição com preview de diff, atalhos de "buscar no arquivo selecionado na árvore".

## 5. Atalhos e o sistema existente

- Todos os novos comandos entram em `CommandId`/`SHORTCUT_DEFS`, com chaves i18n, e são **personalizáveis**, exceto `Esc`.
- Candidatos `Ctrl+D`, `Ctrl+F`, `Ctrl+H`, `Ctrl+Shift+F`, `F3` **não colidem** hoje com atalhos do app **[FATO]**. Ainda assim, estender `conflictFor` para conhecer os atalhos fixos do editor (`Ctrl+B/I/K`, `Ctrl+1..9`) e o keymap do CM, para que o gravador alerte conflitos de verdade.
- `Ctrl+F` e `Ctrl+H` precisam de `preventDefault` para não acionarem os atalhos nativos do WebView2 **[HIP: testar no app]**.
- Suporte a **acordes** (`Ctrl+K Ctrl+D`) é mudança do sistema de atalhos (estado de "primeira parte pressionada" com timeout); decidir se entra na Fase 1 ou se usa `Ctrl+Alt+D` até lá.
- Registrar os atalhos do editor via `domEventHandlers.keydown` + `matchesShortcut`, para respeitar a personalização do usuário e a precedência (`defaultPrevented` do CM vence o handler global).
- `F3`/`Shift+F3` tratados **antes** do `return` sem Ctrl/Meta em `+page.svelte:472`.

## 6. Interface e design

- Seguir `DESIGN.md`: tokens do tema (9 cores), raio 8 px, sombra `0 8px 24px` dos modais, sem cor nova nem "chrome" extra. Painel de arquivo flutuante discreto; painel global na sidebar.
- i18n: novas chaves `search.*` e `multicursor.*` em `pt-BR.json` e `en.json` (chave plana `area.nome`; pt-BR é o fallback). Mensagens de erro do backend continuam em português (limitação já documentada em `I18N.md`).
- Teclado como cidadão de primeira classe: padrão ARIA (`search`, `listbox`/`tree` para resultados, `toolbar` para toggles), foco inicial no campo, `Esc` fecha e devolve o foco, sem armadilha de foco.
- Realce de seleção e cursores respeitam o zoom da aba (CSS zoom no `.doc-host`) e a quebra de linha; testar com ambos, por causa da limitação conhecida de clique/Home/End em parágrafos quebrados.

## 7. Requisitos não funcionais

| Item | Meta |
|---|---|
| Busca no arquivo | Resposta perceptível < 50 ms em documento de 5 mil linhas |
| Busca global | Primeiros resultados < 300 ms em pasta de ~500 `.md`; UI nunca bloqueada; cancelável; consumo de RAM estável (streaming em lotes, sem acumular tudo no backend) |
| Multi-cursor | 200 cursores sem queda visível de fluidez na digitação |
| Memória | Nenhum novo processo residente; crates do backend só as necessárias (`ignore`, `grep-*`/`fancy-regex`) |
| Robustez | Entrada hostil não derruba o app: regex inválido, regex catastrófico (limite de tempo/tamanho do autômato), arquivo gigante, binário, nome de arquivo estranho; erro vira mensagem, nunca pânico |

## 8. Casos de borda a cobrir

1. Ocorrência dentro de tabela renderizada, imagem, bloco de código, link (texto vs destino), título.
2. Substituição que muda o comprimento do texto com N cursores/matches (mapeamento de offsets; aplicar de trás para frente ou via `ChangeSet`).
3. Match vazio (`^`, `$`, `\b`): não entrar em loop infinito no `replaceAll` nem na seleção de todas.
4. Colar com N cursores (N linhas vs 1 texto).
5. Tecla morta e IME com múltiplos cursores; undo/redo.
6. CRLF vs LF, BOM, arquivo não-UTF-8, arquivo maior que o teto, arquivo apagado/renomeado entre a busca e a substituição.
7. Arquivo aberto em duas janelas; arquivo modificado fora do app durante a busca.
8. Acentos: `João` vs `JOÃO` (case-insensitive Unicode; o Zed só faz ASCII **[FATO]**, o Umbra deve casar Unicode), NFC vs NFD (arquivos vindos do Notion/macOS podem estar decompostos).
9. Mudança de aba/pasta raiz durante uma busca em andamento (cancelar e descartar lotes antigos).
10. Seleção e cursores sobre texto escondido pelo live preview (revelar sintaxe sem pular o scroll).

## 9. Decisões pendentes (com padrão recomendado)

| # | Pergunta | Padrão recomendado |
|---|---|---|
| 1 | Busca global só em `.md`/`.markdown` ou incluir `.txt` e outros? | Só markdown na v1; opção de extensões na Fase 4 |
| 2 | Substituição global em arquivos fechados cria `.bak`? | Não; confirmação clara + lixeira/Git; reavaliar |
| 3 | Acorde `Ctrl+K Ctrl+D` já na Fase 1? | Sim se o custo no sistema de atalhos for baixo; senão `Ctrl+Alt+D` |
| 4 | Declarar `@codemirror/search` e rodar `npm install`? | Sim; **ação do operador** (regra: sem processos node/bun por conta própria) |
| 5 | Adicionar vitest para testes de lógica pura (dependência de desenvolvimento nova)? | Sim, aprovado por você antes; testes rodam um arquivo por vez (limite de 5 min) |
| 6 | Abas sem título entram na busca global? | Não na v1 |
| 7 | Motor do backend: `fancy-regex` ou `regex` + ripgrep crates? | `fancy-regex` (paridade com o JS) |

## 10. Plano de testes

O app não tem suíte hoje **[FATO]**. Proposta, preservando a regra de um comando pequeno por vez:

- **Rust (`cargo test`, um crate por vez):** módulo de busca/substituição isolado em funções puras sobre diretórios temporários: CRLF/LF, BOM, não-UTF-8, nomes do Notion com hash e `%20`, acentos e NFC/NFD, match vazio, limite de resultados, cancelamento, gravação atômica, recusa por `mtime` alterado, `.gitignore`/`IGNORED_DIRS`.
- **TypeScript (vitest, se aprovado):** funções puras extraídas do componente — construtor de `SearchQuery`, borda de palavra Unicode, expansão de `$1`, filtro de conflito de atalhos, distribuição de colar em N cursores.
- **Editor (CodeMirror headless em vitest/jsdom, se viável):** `Ctrl+D` repetido, `Ctrl+Shift+L`, `mdDeleteWord`/`tableEnter` com N seleções, `replaceAll` em uma transação, undo.
- **Manual (roteiro obrigatório, pois teclado/IME/zoom não são automatizáveis aqui):** ABNT2 com tecla morta com N cursores; zoom 50–200 % com multi-cursor e realce; parágrafo quebrado; `Ctrl+F`/`Ctrl+H` não abrem o painel nativo do WebView2; busca global na pasta real do RPG; substituição em arquivo aberto e em fechado; arquivo aberto em duas janelas.
- **Desempenho:** 5 mil linhas e 500 arquivos, medindo tempo e RAM antes/depois (script `prototype/scripts/measure.ps1` serve de base).

## 11. Portabilidade para o protótipo nativo (`umbra-core`)

Hoje `Buffer` tem uma única `Selection{anchor, head}` e `Edit` de uma mudança. Para a mesma feature no núcleo nativo:
- `Selections` ordenado e **normalizado** (funde sobreposições), como `EditorSelection` do CM e `Selection::normalize` do Helix **[DOC]**;
- `Transaction` com N mudanças aplicadas atomicamente num único passo de undo (mapeamento de offsets por soma de deltas, ou aplicação de trás para frente);
- composição de tecla morta por `Vec<Composition>`;
- o módulo de busca em Rust (Fase 3) já nasce reutilizável: deve viver num crate sem dependência de Tauri.
Testes com `proptest` para as invariantes de normalização e de mapeamento de offsets.

## 12. Riscos priorizados

1. **Perda de dados** ao gravar em disco por baixo de um editor aberto → regras 1, 2, 4 e 5 da Fase 3.
2. Mesmo arquivo em outra janela / sem watcher → aviso e checagem de `mtime`.
3. `drawSelection` com zoom CSS e quebra de linha (cursor desalinhado) → matriz de teste manual.
4. `Ctrl+clique` em link vs adicionar cursor → `Alt+clique`.
5. `mdDeleteWord`/`tableEnter` com N cursores desbalanceando markdown → adaptar por seleção.
6. Matches invisíveis em widgets e marcadores escondidos → revelar nó ao navegar; contar mesmo assim.
7. Desempenho da busca global e do live preview com muitos cursores → streaming, cancelamento, limite de resultados e de reconstrução.
8. Divergência de dialeto de regex (JS vs Rust) e `\b` não-Unicode no JS → borda de palavra própria, mensagens claras.
9. Conflitos de atalho não detectados → estender `conflictFor`.
10. `@codemirror/search` só transitivo e sem rede de testes → declarar dependência e criar testes.

## 13. Ordem de entrega e critérios de aceite

1. **Fase 1** — aceite: `Ctrl+D` ×N seleciona ocorrências com acentos; `Ctrl+Shift+L`, `Ctrl+U`, `Alt+clique`, `Esc` funcionam; digitar, apagar palavra, `Enter` em tabela e desfazer com N cursores não corrompem o markdown; um passo de undo por ação.
2. **Fase 2** — aceite: `Ctrl+F`/`Ctrl+H` abrem o painel próprio; contador, navegação, regex e palavra inteira corretos para português; `replaceAll` desfeito com um único `Ctrl+Z`; tudo por teclado.
3. **Fase 3** — aceite: busca global em streaming e cancelável; resultado abre no ponto exato; substituição em aberto vai pelo editor e em fechado é atômica e recusa arquivo alterado; nenhum cenário perde dado (roteiro da seção 10).
4. **Fase 4** — por demanda.

Execução (após aprovação): cada fase vira um PRD temporário no scratchpad e é entregue a subagentes Sonnet, um módulo por vez, com as regras de commit/push/processos repassadas por escrito.
