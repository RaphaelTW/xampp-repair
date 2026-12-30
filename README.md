# XAMPP Repair

[![CI](https://github.com/RaphaelTW/xampp-repair/actions/workflows/ci.yml/badge.svg)](https://github.com/RaphaelTW/xampp-repair/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/RaphaelTW/xampp-repair)](https://github.com/RaphaelTW/xampp-repair/releases/latest)
[![Licença MIT](https://img.shields.io/badge/licen%C3%A7a-MIT-blue.svg)](LICENSE)

Aplicativo leve para Windows, feito em Rust, que automatiza dois procedimentos de reparo do XAMPP: parar o serviço WAS para liberar o Apache e diagnosticar falhas do MySQL, recuperar especificamente o mecanismo Aria e manter uma opção de reparo simples pelo backup do XAMPP.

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
- Para o reparo inteligente: `mysql\data`, `mysql\bin\aria_chk.exe`, `mysql\bin\mysqld.exe`, `mysql\bin\my.ini`, o log `mysql_error.log` e espaço livre para uma cópia completa de `data`.
- Para o reparo simples: `mysql\data`, `mysql\backup` compatível e `data\ibdata1`. Esse modo mantém o procedimento antigo.

O executável não tem assinatura digital; o Windows pode mostrar o editor como desconhecido. Faça o download pelo repositório oficial.

## Como usar

1. Clique em **Diagnosticar MySQL (somente leitura)** para identificar a última tentativa registrada no log. Para aplicar um reparo, pare o **MySQL no painel do XAMPP** e mantenha-o parado até o fim.
2. Abra `xampp-repair.exe` e aceite a solicitação de administrador do Windows.
3. Confira a instalação em `C:\xampp`. Se estiver em outro local, clique em **Escolher pasta…** e selecione a pasta que contém `xampp-control.exe`.
4. Marque **Apache**, **MySQL** ou clique em **Selecionar ambos**.
5. Clique em **Reparar selecionados** e acompanhe os detalhes na janela.
6. Aguarde a conclusão. O reparo inteligente do MySQL tenta iniciá-lo e aguarda a confirmação de prontidão. No reparo simples e no Apache, inicie os serviços pelo painel do XAMPP. Confira os bancos após qualquer reparo.

O último caminho utilizado é lembrado. O modo inteligente tenta iniciar o MySQL somente após recuperar e verificar o Aria; nenhum procedimento é executado apenas por abrir o programa. Quando ambos são selecionados, os resultados são registrados separadamente; uma falha no Apache não impede a tentativa do procedimento MySQL.

> **Antes de reparar o MySQL:** preserve uma cópia externa dos bancos importantes. O modo inteligente tenta recuperar somente uma falha Aria reconhecida e preserva a cópia original integralmente. Ele não repara corrupção InnoDB. O modo simples mistura arquivos da data original com o backup e pode causar inconsistências InnoDB; utilize-o apenas conhecendo esse limite.

## O que cada reparo faz

### Apache

Consulta o serviço WAS (*Windows Process Activation Service*) e, quando necessário, executa o equivalente a:

```cmd
net stop was /y
```

Confere se o serviço foi parado e informa se ele já estava parado ou não existe. O comando também para serviços dependentes, como componentes do IIS. Não altera a configuração de inicialização do WAS.

Esse procedimento atende ao conflito com o WAS. Erros de configuração, outras portas ocupadas ou outros problemas do Apache precisam de diagnóstico próprio.

### MySQL: reparo inteligente (padrão)

O diagnóstico lê até os últimos 2 MiB de `mysql/data/mysql_error.log` e considera somente o início mais recente reconhecido. Mensagens de falhas antigas não disparam reparos em uma sessão posterior que iniciou normalmente. A ausência de um início reconhecido ou de um log legível impede o reparo.

| Diagnóstico | Comportamento |
| --- | --- |
| Falha de recuperação ou inicialização Aria | Permite recuperar tabelas Aria em uma cópia completa. |
| Corrupção ou sequências incompatíveis InnoDB | Bloqueia alterações; orienta recuperação isolada e restauração SQL. |
| Porta ocupada | Informa o conflito; não altera os dados nem encerra processos. |
| Acesso negado | Orienta conferir permissões; não substitui arquivos. |
| Tablespaces ausentes sem falha Aria | Bloqueia o reparo automático e orienta diagnóstico específico. |
| Falha desconhecida, log ausente ou início normal | Não aplica reparos. |

Erros explícitos de corrupção InnoDB têm prioridade mesmo se também houver falha Aria. Avisos sobre arquivos antigos ausentes são apresentados separadamente; recuperar Aria não corrige esses resíduos. A mensagem isolada de falha em `mysql.plugin` não é suficiente para autorizar reparo.

Ao escolher **MySQL → Reparo inteligente → Reparar selecionados**, o programa:

1. Exige MySQL/MariaDB parado e identifica a falha Aria no último início do log.
2. Confere os caminhos e a ferramenta `aria_chk.exe` da instalação escolhida. Configurações com caminhos externos de dados/logs ou `!include` são recusadas.
3. Copia **toda a pasta `data`**, incluindo arquivos InnoDB, logs, tabelas de sistema e demais arquivos, para `data_preparacao_DD-MM-AA_HH-MM-SS_FRACAO`. Verifica cada cópia byte a byte.
4. Na cópia, executa `aria_chk --safe-recover`, `--zerofill` e `--check --read-only` para cada tabela `.MAI`. Nenhuma ferramenta é executada contra a `data` ativa.
5. Preserva o controle e os segmentos de log Aria da cópia em `recovery_aria_.../aria_original`, permitindo que o servidor os recrie na próxima inicialização. **Não remove nem substitui os logs InnoDB.**
6. Somente após todas as verificações passarem e uma nova conferência de processos, renomeia a original para `data_old_...` e ativa a cópia recuperada. Se a ativação falhar, tenta restaurar a original.
7. Tenta iniciar `mysqld.exe` com `mysql/bin/my.ini`, sem janela de terminal, e aguarda até 30 segundos pela mensagem nova `ready for connections`. A saída é acrescentada a `data/mysql_error.log`; o registro dessa tentativa também é salvo na pasta de recuperação. O MySQL permanece ativo quando inicia.
8. Se o processo encerrar ou não confirmar prontidão, informa a falha e preserva os arquivos. Um processo que continua ativo após o prazo não é encerrado à força. Não há retorno automático após uma tentativa de início, porque o servidor pode ter gravado dados na cópia recuperada.

O programa não pede credenciais, não executa SQL e não promete integridade lógica completa a partir das verificações offline ou da confirmação de prontidão. Uma falha de cópia ou de qualquer etapa Aria mantém a `data` original no lugar. Cópias incompletas são mantidas para inspeção e não devem ser ativadas manualmente.

**Limites:** mantenha o MySQL parado durante toda a operação. As consultas de processos são repetidas, mas não impedem outro programa de iniciar o serviço entre elas. Outra instalação em execução também bloqueia o reparo. Não use caminhos de rede nem execute simultaneamente em contas diferentes. Links e junções nos caminhos processados são recusados. As configurações suportadas mantêm os dados e logs na pasta `mysql/data` da instalação selecionada. O diagnóstico cobre mensagens reconhecidas, não todas as causas possíveis de falha.

### MySQL: reparo simples (com backup)

Mantém, por solicitação do usuário, o procedimento anterior:

1. Exige MySQL parado e prepara uma pasta nova.
2. Copia `mysql/backup`, exceto seu `ibdata1`.
3. Acrescenta as pastas dos bancos originais que não coincidem com pastas do backup.
4. Copia o `ibdata1` original. Outros arquivos avulsos da raiz original não acompanham os dados.
5. Verifica as cópias byte a byte, preserva a original em `data_old_...` e ativa a preparação.
6. O usuário inicia o MySQL manualmente pelo XAMPP.

**Esse modo não diagnostica nem repara a integridade dos bancos.** Ele pode combinar dados atuais com logs InnoDB antigos do backup, causando erros de sequência. A interface identifica esse risco antes do botão de reparo. Para falha Aria, prefira o modo inteligente, que preserva os arquivos InnoDB do mesmo conjunto.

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

Os testes usam instalações fictícias e uma ferramenta Aria simulada, incluindo o procedimento simples anterior e a validação das mensagens novas de inicialização. Verificam classificação do último início, bloqueio de erros InnoDB, preservação integral da original, falhas em cada etapa, caminhos externos e bloqueio por processos ativos. Não executam reparos no XAMPP real nem validam recuperação lógica ou inicialização do servidor. A integração contínua também verifica o build de distribuição no Windows.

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
