# umbra_explorer_command

DLL COM (`cdylib`, só Windows x64) que implementa `IExplorerCommand` e adiciona "Abrir com Umbra" ao menu de contexto moderno do Windows 11 (arquivos `.md`/`.markdown`, pastas e fundo de pasta).

- Carregada pelo Explorer por um pacote sparse (`AppxManifest.xml` em `src-tauri/windows/appx/`), com o CLSID `7097A35F-2837-40BF-9259-68A6E84EF60C`.
- Fica em `<instalação>\appx\umbra_explorer_command.dll`; o `Invoke` abre `<instalação>\umbra.exe <caminho>` (um processo por item, no máximo 10).
- Crate independente (não faz parte de workspace). Dependências: só `windows` e `windows-core` 0.62.
- Perfil release com `panic = "unwind"`; toda borda COM usa `catch_unwind` e devolve `E_FAIL` em caso de pânico.
- Build: `scripts/build-appx.ps1` (na raiz do repositório) compila, empacota e assina.
