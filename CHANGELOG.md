# Changelog

As versões deste projeto utilizam tags no formato `vMAJOR.MINOR.PATCH`.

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
