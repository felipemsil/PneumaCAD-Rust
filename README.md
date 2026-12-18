# PneumaCAD em Rust

Projeto de redes de ar comprimido para Windows, escrito em Rust com [egui/eframe](https://github.com/emilk/egui). É a reescrita do PneumaCAD (a versão original, em Python, segue no repositório próprio dela) e lê e grava o mesmo formato `.pnm`.

**Baixar:** o instalador `PneumaCAD-setup-x64.exe` fica em [Releases](https://github.com/felipemsil/PneumaCAD-Rust/releases). Depois de instalado, o PneumaCAD se atualiza sozinho a partir das versões publicadas aqui.

## Rodar

Precisa do Rust (rustup, 1.85 ou mais novo).

```powershell
cargo run --release
```

Para abrir um projeto direto: `cargo run --release -- tests\data\fabrica-modelo.pneuma`. O executável fica em `target\release\pneumacad.exe` (cerca de 9 MB, sem dependências, sem console).

Compilar o `.exe` do Windows a partir do Linux: `rustup target add x86_64-pc-windows-gnu`, instalar `gcc-mingw-w64` e rodar `cargo build --release --target x86_64-pc-windows-gnu`.

Testes: `cargo test --release`.

## Instalador e atualização automática

`installer/build.sh` gera, a partir do Linux, o `PneumaCAD.exe` e o instalador `target/instalador/PneumaCAD-setup-x64.exe` (NSIS: `apt install nsis gcc-mingw-w64`). O instalador:

- instala só para o usuário, sem pedir administrador, em `%LOCALAPPDATA%\Programs\PneumaCAD`;
- cria atalhos no Menu Iniciar e (opcional) na Área de Trabalho;
- associa `.pnm` ao PneumaCAD e o põe em "Abrir com…" para `.dxf` (opcional);
- registra o desinstalador em Configurações › Aplicativos; desinstalar não apaga projetos nem registros;
- aceita `/S` (silencioso) e `/RELAUNCH` (abre o app no fim).

A cópia instalada procura versões novas ao abrir, no máximo a cada 6 horas (desliga em **? › Procurar ao abrir**; **? › Procurar atualizações** busca na hora). Ela consulta o GitHub Releases deste repositório (`felipemsil/PneumaCAD-Rust`, público) e só aceita uma versão que:

- tenha a tag `vX.Y.Z`, maior que a versão do app (`Cargo.toml`);
- não seja rascunho nem pré-lançamento;
- traga o arquivo `PneumaCAD-setup-x64.exe`, baixado só do próprio repositório.

O download confere o tamanho e o SHA-256 publicados pelo GitHub. Depois o app fecha (perguntando antes se há alterações não salvas), roda o instalador em silêncio e abre de novo. Sem rede ou sem versão nova, nada aparece; só fica no registro.

Para publicar uma versão nova, basta aumentar `version` no `Cargo.toml` e enviar à `main`. O workflow `.github/workflows/publicar-versao.yml` vê que ainda não existe a tag `vX.Y.Z` com esse número, roda os testes no Windows, monta o `.exe` e o instalador, cria a tag e publica a versão com o `PneumaCAD-setup-x64.exe` anexado. As cópias instaladas encontram a versão na próxima abertura. Cada versão enviada à `main` fica pública na hora.

Também funciona criar a tag à mão (`git tag v0.7.0` e `git push origin v0.7.0`) ou pelo site, em **Releases › Draft a new release**: o workflow monta o instalador e troca o anexo. Se a versão já existir, nada é criado em dobro.

O executável não é assinado, então o Windows SmartScreen pode avisar na primeira vez ("Mais informações › Executar assim mesmo").

## Servidor MCP (para agentes de IA)

`pneumacad mcp` abre o PneumaCAD sem janela, como servidor [MCP](https://modelcontextprotocol.io) por stdin/stdout. Assim um agente (Claude Desktop, Claude Code ou outro cliente MCP) cria, abre, desenha, consulta e salva projetos, que depois abrem normalmente na janela.

Ferramentas:

| Ferramenta | O que faz |
| --- | --- |
| `novo_projeto` | Projeto vazio, ou o exemplo da fábrica modelo |
| `abrir_arquivo` | Abre um `.pnm`/`.pneuma`, ou um `.dxf` como projeto novo |
| `importar_dxf` | Insere um `.dxf` no projeto aberto |
| `salvar_projeto` | Salva em `.pnm` |
| `resumo` | Contagens, limites e totais da rede |
| `listar_elementos` | Elementos com id, tipo, camada, pontos e propriedades |
| `desenhar` | Tronco, ramal, parede, linha, cota, polilinha, círculo, arco, retângulo, elipse, ambiente, texto |
| `inserir_componente` | Os 14 componentes ISO 1219 |
| `alterar_propriedades` | Muda propriedades de elementos |
| `apagar` | Apaga pelo id |
| `transformar` | Mover, copiar, girar, espelhar, escala |
| `matriz` | Matriz retangular ou polar |
| `desfazer` | Desfaz a última alteração do servidor |
| `materiais` | Tubos por diâmetro e material, componentes e consumo |

Exemplo para o Claude Desktop (`claude_desktop_config.json`), com o caminho da instalação:

```json
{
  "mcpServers": {
    "pneumacad": {
      "command": "C:\\Users\\SEU_USUARIO\\AppData\\Local\\Programs\\PneumaCAD\\PneumaCAD.exe",
      "args": ["mcp"]
    }
  }
}
```

No Claude Code: `claude mcp add pneumacad -- "C:\Users\SEU_USUARIO\AppData\Local\Programs\PneumaCAD\PneumaCAD.exe" mcp`.

O servidor trabalha sobre arquivos e não mexe numa janela aberta: salve pelo agente e abra (ou reabra) o `.pnm` na janela.

## O que já funciona

- **Visual:** tons de azul da versão em Python, abas no cabeçalho (Início e o projeto), caixa de comando centralizada (Ctrl+L), faixa fina de ferramentas no topo (Desenho, Modificar, Rede de ar, Anotar, Ferramentas, Vista: o nome da categoria em texto e, ao lado, só os ícones; Estilo, Camadas e Matriz abrem da direita da faixa), propriedades à direita (Ctrl+1), barra de estado com coordenadas, totais da rede e Encaixe/Na grade/Orto/Grade, cursor em anel e tela de início em galeria de cards, igual à do EletroSim ("Novo projeto" e um card por projeto recente com a miniatura da rede de ar, data e pasta; busca pelo nome; os exemplos ficam em Menu › Ver exemplos). Os botões da faixa são só o ícone, sem fundo nem borda (a ferramenta ativa fica azul, e o nome aparece ao passar o mouse), e os componentes da Rede de ar mostram o próprio símbolo ISO. O zoom vai de 0,00001 a 100 000 px/m (a grade se divide até 1 mm).
- **Arquivos:** abre `.pnm` e `.pneuma` e salva `.pnm` no mesmo formato da versão em Python (o teste `tests/formato.rs` confere que o arquivo salvo é idêntico, byte a byte, ao do Python). Cópia `nome.pnm.bak` ao regravar, aviso de alterações não salvas ao fechar, abrir ou criar outro.
- **Desenho:** parede (linha dupla, espessura e preenchimento), linha, polilinha (Enter/botão direito termina, C fecha, Backspace volta), círculo, arco por 3 pontos, retângulo, elipse, ambiente, cota, texto. Cor, tipo de linha, espessura e hachura.
- **Rede de ar:** tronco e ramal em cliques contínuos, curva lenta ou joelho nos cantos (um a um ou todos), tês e pontas abertas marcados, e os 14 componentes ISO 1219 (válvula, consumo, purgador, compressor, resfriador, reservatório, secador, filtro, separador, separador de água e óleo, lubrifil, regulador, lubrificador, manômetro), com designação automática (0V1, PC01…) e rotação (Espaço).
- **Pontos livres:** por padrão o clique fica onde o mouse está (o tronco começa em qualquer ponto); o encaixe nos objetos (F9) continua ligado e prender à grade é opcional (Shift+F9, ou Vista › Prender à grade). O passo da grade vai de 0,01 a 100 m e começa em 0,01 m em projetos novos.
- **Edição:** seleção por clique, Shift, janela e cruzamento; mover arrastando; alças para editar pontos; mover, copiar e apagar; medir; desfazer e refazer (200 passos); camadas com mostrar, esconder e bloquear.
- **Modificar, como no AutoCAD:** girar (RO), espelhar (MI), escala (SC), deslocar/paralela (O), aparar (TR), estender (EX), concordar (F), chanfrar (CHA), quebrar (BR), explodir (X), matriz retangular (AR linhas colunas dx dy) e matriz polar. Cada ferramenta mostra a prévia antes do clique e os parâmetros na faixa, ao lado dos ícones.
- **DXF:** abre `.dxf` (ASCII, R12 a R2018) como projeto novo ou insere no projeto aberto (menu › Importar DXF…), na camada Planta baixa: linhas, polilinhas com arcos, círculos, arcos, elipses, splines, textos, MTEXT e blocos (com rotação, escala, espelho e MINSERT). Lê a unidade do arquivo ($INSUNITS) ou sugere pelo tamanho, deixa trocar, e pode trazer o desenho para perto da origem. Pula camadas desligadas e o espaço do papel. DXF binário e DWG são recusados com aviso.
- **Precisão:** grade, ortogonal, encaixe em extremidades, meios, centros, quadrantes, inserção, interseção e perpendicular, distância digitada na direção do cursor, coordenadas absolutas, relativas (`@2,3`) e polares (`@5<90`).
- **Comandos** com os mesmos nomes da versão em Python (TRONCO 0 0 10 0, RAMAL, PAREDE, CIRCULO 10 10 3, PL 0,0 5,0 5,3, TEXTO 2 3 Produção, VALVULA 18 10 90, MOVER 2 3, COPIAR, GIRAR 45, PASSO 0,5, Z E, DESFAZER…), com Tab para completar, ↑/↓ para o histórico e sugestão quando o nome vem errado.
- **Registro de eventos do PR #9:** `%LOCALAPPDATA%\PneumaCAD\logs\pneumacad-rust.log` (separado do log da versão em Python), girando em 4 arquivos de 1 MB; aviso na tela quando há erro; janela Registro de eventos (menu ou ?) com filtro por nível, busca, copiar e abrir a pasta; relatório de falha em `logs\falhas\` e aviso na próxima abertura. `PNEUMACAD_LOG=DEBUG` registra também os detalhes.

## Logo e tela de carregamento

O logo é o "P" branco de canto chanfrado num quadrado azul de cantos arredondados, com "CAD" escrito embaixo (nos ícones de até 24 px, só o P), desenhado por geometria em `src/logo.rs` (sem arquivos de imagem no código). Ele vira o ícone da janela, o ícone embutido no `.exe` (`build.rs` + `assets/pneumacad.rc`) e os ícones do instalador em `assets/` (`pneumacad.ico` do app e `pneumacad-arquivo.ico` dos projetos `.pnm`: folha azul deitada com dobra no canto, o P branco, um manômetro e traços de tubulação). Para gerar de novo as imagens: `cargo run --release --example logo -- pasta` e converter os `.pam` com o ImageMagick.

Ao abrir, o programa mostra a tela de carregamento "Planta técnica" (`src/splash.rs`) numa janela pequena e centralizada por cerca de 1,4 s, enquanto a rede de ar vai sendo desenhada; um clique ou Esc pula. Depois a janela ganha bordas e abre maximizada, já com o arquivo pedido aberto. Prévia em loop: `cargo run --release --example tela_de_carregamento`.

## O que ainda falta (existe só na versão em Python)

- Dimensionamento da rede, calculadora e verificação de projeto.
- Vista isométrica.
- Folhas ABNT e exportação PDF; exportação SVG, CSV, HTML e lista de materiais/memorial.
- Exportar DXF e usar DXF como fundo travado.
- Alinhar, alongar (stretch) e hachura em DXF.
- Área de transferência entre projetos.

## Organização

| Arquivo | Conteúdo |
| --- | --- |
| `src/model.rs` | Projeto, elementos, camadas, leitura e gravação do `.pnm` com as mesmas validações |
| `src/geom.rs` | Contornos, encaixes, alças, cantos e curvas/joelhos, hachuras |
| `src/symbols.rs` | Símbolos ISO 1219 e designações |
| `src/render.rs` | Desenho da planta (grade, paredes, rede, símbolos, rótulos) |
| `src/commands.rs` | Interpretação da caixa de comando |
| `src/app.rs` | Janela, ferramentas e interação |
| `src/edit_ops.rs` | Operações de modificar (aparar, estender, deslocar, espelhar, matriz…) |
| `src/elements.rs` | Valores padrão de elementos novos e validação |
| `src/dxf.rs` | Leitor de DXF próprio e conversão para o projeto |
| `src/mcp.rs` | Servidor MCP (`pneumacad mcp`) |
| `src/logo.rs` | Logo (geometria e rasterização para ícones e telas) |
| `src/splash.rs` | Tela de carregamento |
| `assets/` | Ícones do app e dos arquivos `.pnm`, logo em PNG |
| `src/update.rs` | Atualização automática pelo GitHub Releases |
| `installer/` | Instalador NSIS e script de montagem |
| `.github/workflows/` | Testes a cada envio e publicação da versão quando o número muda |
| `src/logs.rs` | Registro de eventos e relatórios de falha |
| `src/history.rs` | Desfazer e refazer |
