# XAMPP Repair

[![CI](https://github.com/RaphaelTW/xampp-repair/actions/workflows/ci.yml/badge.svg)](https://github.com/RaphaelTW/xampp-repair/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/RaphaelTW/xampp-repair)](https://github.com/RaphaelTW/xampp-repair/releases/latest)
[![Licença MIT](https://img.shields.io/badge/licen%C3%A7a-MIT-blue.svg)](LICENSE)

Aplicativo leve para Windows, feito em Rust, que automatiza dois procedimentos de reparo do XAMPP: parar o serviço WAS para liberar o Apache e reconstruir a pasta de dados do MySQL preservando a pasta original.

Interface em português, seleção da instalação do XAMPP e execução sem janela de terminal na versão de distribuição.

## Baixar e executar

**[Baixe a versão mais recente](https://github.com/RaphaelTW/xampp-repair/releases/latest).**

| Arquivo | Conteúdo |
| --- | --- |
| [`xampp-repair.exe`](https://github.com/RaphaelTW/xampp-repair/releases/latest/download/xampp-repair.exe) | Aplicativo pronto para Windows x64. |
| `xampp-repair-v<VERSÃO>-windows-x64.zip` | Executável, README e licença MIT. Recomendado para guardar ou compartilhar o pacote. |
| `SHA256SUMS.txt` | Resumos SHA-256 dos arquivos da distribuição. |

Para usar, basta o executável; não é necessário baixar o código-fonte, a pasta `target`, Rust, Node.js ou Electron. Se baixar o ZIP, extraia-o antes de executar.

### Requisitos para usar

- Windows 10 ou 11 de 64 bits. Outras versões e arquiteturas não foram validadas.
- XAMPP instalado, com `xampp-control.exe` na pasta principal.
- Permissão de administrador: a versão de distribuição solicita elevação pelo Windows ao abrir.
- [Microsoft Visual C++ Redistributable x64](https://learn.microsoft.com/en-us/cpp/windows/latest-supported-vc-redist/). Se aparecer um erro sobre `VCRUNTIME140.dll`, instale o [pacote oficial da Microsoft](https://aka.ms/vc14/vc_redist.x64.exe) e abra o aplicativo novamente.
- Para o reparo do MySQL: pastas `mysql\data` e `mysql\backup` da mesma instalação/versão, arquivo `data\ibdata1` e espaço livre para preparar outra cópia dos dados selecionados.

O executável não tem assinatura digital; o Windows pode mostrar o editor como desconhecido. Faça o download pelo repositório oficial.

## Como usar

1. Pare o **MySQL no painel do XAMPP**, se pretende reparar o MySQL. Mantenha-o parado até o fim do procedimento.
2. Abra `xampp-repair.exe` e aceite a solicitação de administrador do Windows.
3. Confira a instalação em `C:\xampp`. Se estiver em outro local, clique em **Escolher pasta…** e selecione a pasta que contém `xampp-control.exe`.
4. Marque **Apache**, **MySQL** ou clique em **Selecionar ambos**.
5. Clique em **Reparar selecionados** e acompanhe os detalhes na janela.
6. Aguarde a conclusão. Inicie os serviços pelo painel do XAMPP e confira se os bancos podem ser acessados.

O último caminho utilizado é lembrado. O programa não inicia os serviços automaticamente e não executa reparos apenas por ser aberto. Quando ambos são selecionados, os resultados são registrados separadamente; uma falha no Apache não impede a tentativa do procedimento MySQL.

> **Antes de reparar o MySQL:** preserve uma cópia externa dos bancos importantes. A operação automatiza a reconstrução de arquivos descrita abaixo, sem garantir a recuperação de bancos corrompidos ou a consistência lógica de tabelas InnoDB. O backup precisa ser compatível com a instalação utilizada.

## O que cada reparo faz

### Apache

Consulta o serviço WAS (*Windows Process Activation Service*) e, quando necessário, executa o equivalente a:

```cmd
net stop was /y
```

Confere se o serviço foi parado e informa se ele já estava parado ou não existe. O comando também para serviços dependentes, como componentes do IIS. Não altera a configuração de inicialização do WAS.

Esse procedimento atende ao conflito com o WAS. Erros de configuração, outras portas ocupadas ou outros problemas do Apache precisam de diagnóstico próprio.

### MySQL

Exemplo para `C:\xampp\mysql`:

1. Verifica os caminhos necessários e consulta os processos do Windows. Interrompe se encontrar `mysqld.exe` ou `mariadbd.exe`, ou se a consulta falhar.
2. Cria uma pasta `data_preparacao_DD-MM-AA_HH-MM-SS_FRACAO` ao lado de `data`.
3. Copia **todo o conteúdo de `backup`, exceto o `ibdata1` da raiz**, para a preparação.
4. Copia recursivamente as pastas da `data` original cujos nomes não coincidem com pastas copiadas de `backup`. A comparação não diferencia maiúsculas e minúsculas; as pastas de sistema vindas de `backup` prevalecem.
5. Copia o **`ibdata1` da `data` original** para a preparação. Outros arquivos avulsos da raiz original não são copiados.
6. Confere as cópias byte a byte e consulta novamente os processos do MySQL.
7. Renomeia a original para `data_old_DD-MM-AA_HH-MM-SS_FRACAO` e ativa a preparação como `data`.

A data, hora e fração evitam sobrescrever recuperações feitas no mesmo dia. A preparação antecipada mantém a `data` original no lugar durante a cópia e produz o conteúdo final descrito acima.

Se a cópia falhar, a original permanece no lugar. Se a ativação falhar após renomear a original, o programa tenta restaurar o nome `data` e informa o resultado. Pastas de preparação incompletas são mantidas para inspeção; backups antigos não são apagados automaticamente.

O programa não encerra o MySQL à força, recusa links e junções encontrados nos caminhos processados e evita duas janelas simultâneas na mesma conta do Windows.

**Limites:** outra instalação do MySQL em execução também bloqueia o procedimento. A consulta de processos não impede que alguém inicie o serviço depois dela. Mantenha o MySQL parado durante toda a operação. Não utilize o reparo em bancos ativos, caminhos de rede ou simultaneamente em contas diferentes.

Uma mensagem de conclusão confirma o procedimento de arquivos ou a parada do WAS. A inicialização dos serviços e a integridade dos bancos devem ser conferidas depois, no XAMPP.

## Registros e recuperação

O caminho escolhido e os registros ficam em:

```text
%LOCALAPPDATA%\XamppRepair
```

Use **Abrir registros** para acessar essa pasta ou **Copiar detalhes** para copiar as mensagens. Os registros contêm caminhos, nomes e resultados das operações, sem incluir o conteúdo dos bancos. Ao abrir uma issue, remova informações pessoais dos caminhos antes de compartilhar os logs.

### Desfazer o procedimento MySQL

Com o MySQL parado:

1. Preserve a `data` criada pelo reparo renomeando-a para um nome livre, por exemplo `data_reparo_preservada`.
2. Renomeie a pasta `data_old_...` correspondente para `data`.
3. Consulte o log do MySQL para investigar a causa original antes de tentar outro reparo.

Restaurar a pasta original também restaura o estado que apresentava o erro. Não misture arquivos de tentativas diferentes.

## Compilar a partir do código-fonte

As dependências de desenvolvimento abaixo são necessárias apenas para compilar. Quem baixa o executável não precisa delas.

### 1. Instalar as ferramentas

- [Git para Windows](https://git-scm.com/downloads/win), para clonar o repositório.
- [Rust estável via rustup](https://rust-lang.org/tools/install/), com o toolchain `stable-x86_64-pc-windows-msvc`.
- [Visual Studio Build Tools](https://visualstudio.microsoft.com/visual-cpp-build-tools/), com a carga de trabalho **Desenvolvimento para desktop com C++**, compilador MSVC x64/x86 e Windows SDK. O projeto inclui um arquivo [`.vsconfig`](.vsconfig) com os componentes utilizados.

Se utiliza o WinGet, os Build Tools podem ser instalados com:

```powershell
winget install --id Microsoft.VisualStudio.2022.BuildTools --exact --override "--wait --passive --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended"
```

Aguarde a instalação e reabra o terminal. Configure o Rust para o target utilizado na distribuição:

```powershell
rustup default stable-x86_64-pc-windows-msvc
rustup component add rustfmt clippy
```

### 2. Baixar o projeto

```powershell
git clone https://github.com/RaphaelTW/xampp-repair.git
cd xampp-repair
```

Se o projeto já estiver em `C:\scripts\xampp-repair`, entre diretamente nessa pasta.

### 3. Gerar o executável

```powershell
cargo build --release --locked
```

Saída:

```text
target\release\xampp-repair.exe
```

No diretório sugerido, o caminho completo será `C:\scripts\xampp-repair\target\release\xampp-repair.exe`. As bibliotecas Rust são baixadas automaticamente pelo Cargo; o `Cargo.lock` fixa as versões utilizadas.

O build `release` usa o subsistema Windows, sem console, e inclui o pedido de administrador no manifesto MSVC. Builds de depuração e testes não solicitam UAC automaticamente. Para testar reparos pelo aplicativo em modo de depuração, abra-o com as permissões necessárias.

### 4. Executar as verificações

```powershell
cargo fmt --check
cargo test --locked
cargo clippy --locked --all-targets -- -D warnings
```

Os cinco testes usam instalações fictícias em pastas temporárias. Verificam a seleção de arquivos, preservação da original, falta de `ibdata1`, bloqueio por processo ativo, processo iniciado durante a preparação e colisão de nomes. Não executam reparos no XAMPP real nem validam a recuperação lógica de bancos. A integração contínua também verifica o build de distribuição no Windows.

### Dependências principais

| Biblioteca | Finalidade |
| --- | --- |
| [`eframe` / `egui`](https://github.com/emilk/egui) | Interface gráfica nativa. |
| [`rfd`](https://github.com/PolyMeilex/rfd) | Diálogos de seleção de pasta e mensagens. |
| [`chrono`](https://github.com/chronotope/chrono) | Datas dos backups e dos registros. |

### Problemas ao compilar ou executar

| Mensagem ou situação | Como resolver |
| --- | --- |
| `link.exe not found` | Instale os Build Tools com MSVC e Windows SDK. Reabra o terminal; se necessário, utilize o **Developer PowerShell for VS**. |
| `cargo` não é reconhecido | Instale Rust pelo rustup e reabra o terminal para atualizar o `PATH`. |
| `VCRUNTIME140.dll` ausente | Instale o Visual C++ Redistributable x64 pelo link oficial na seção de requisitos. |
| MySQL em execução | Pare as instâncias de MySQL/MariaDB antes de repetir. |
| Erro durante a preparação | Consulte o registro, confira o espaço em disco e as permissões. Não apague a pasta original. |
| O serviço continua sem iniciar | Consulte os logs do Apache/MySQL; este aplicativo cobre os procedimentos documentados, sem diagnosticar todas as causas. |

## Licença

Distribuído sob a [licença MIT](LICENSE). Copyright © 2026 Raphael Laurentino da Silva. O XAMPP Repair é um projeto independente, sem afiliação com o Apache Friends.
