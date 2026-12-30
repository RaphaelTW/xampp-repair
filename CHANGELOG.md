# Changelog

As versões deste projeto utilizam tags no formato `vMAJOR.MINOR.PATCH`.

## [0.2.0] - 2026-12-30

- Diagnóstico somente de leitura do último início do MySQL, com identificação de falha Aria, corrupção InnoDB, conflito de porta, acesso negado e tablespaces ausentes.
- Recuperação Aria em cópia completa da pasta `data`, com `aria_chk`, normalização e verificação antes da ativação; original e logs Aria anteriores preservados.
- Preservada a reconstrução anterior com `mysql/backup` como Reparo simples, separada do Reparo inteligente padrão e identificada com seus riscos.
- Bloqueio de recuperação inteligente para erros desconhecidos ou InnoDB; tentativa automática de iniciar o MySQL após recuperar Aria, com confirmação de prontidão sem pedir credenciais.
- Testes de falhas de ferramentas, diagnóstico e preservação dos arquivos.

## [0.1.0] - 2026-12-23

### Adicionado

- Interface gráfica em português para Windows x64, com seleção da instalação do XAMPP.
- Reparo do Apache por parada do WAS e de seus serviços dependentes.
- Preparação da pasta de dados do MySQL com o backup da instalação e o `ibdata1` original.
- Preservação da pasta original com data/hora, verificação das cópias byte a byte e tentativa de restauração se a ativação falhar.
- Verificação de processos MySQL/MariaDB antes da cópia e antes da troca das pastas.
- Registros locais, cópia dos detalhes e memória do caminho escolhido.
- Testes com dados fictícios e integração contínua no Windows.
- Documentação de download, uso, dependências, compilação e recuperação.

### Desenvolvimento

- Elevação via UAC restrita aos builds de distribuição, permitindo testes de depuração pelo Cargo.

[0.1.0]: https://github.com/RaphaelTW/xampp-repair/releases/tag/v0.1.0

[0.2.0]: https://github.com/RaphaelTW/xampp-repair/compare/v0.1.0...v0.2.0
