# Índice do projeto Baluarte

Este arquivo serve como mapa rápido do repositório. Ele descreve a organização atual dos arquivos e aponta onde procurar cada parte do código.

## Estrutura

```text
Baluarte/
├── .github/                 # Configurações e automações do GitHub
├── src/
│   ├── main.rs              # Inicialização, loop principal, interface,
│   │                        # chunks, renderização e integração dos sistemas
│   ├── biomes.rs            # Distribuição espacial e pesos dos biomas
│   └── generation/
│       ├── mod.rs           # Ponto de entrada da geração procedural:
│       │                    # módulos e sementes independentes por sistema
│       ├── rocks.rs         # Configurações e geração das formações
│       │                    # rochosas por bioma
│       ├── stones.rs        # Seleção determinística de pedras isoladas
│       ├── trees.rs         # Geração de candidatos a árvores
│       ├── lakes.rs         # Geração e geometria dos lagos
│       ├── rivers.rs        # Geração independente das rotas dos rios
│       ├── composition.rs   # Combinação e ocupação dos elementos naturais
│       └── water.rs         # Configurações e conversões dos sistemas de água
├── Cargo.toml               # Dependências e configuração do projeto Rust
├── README.md                # Visão geral e instruções do projeto
├── run_game.bat             # Inicialização do jogo no Windows
└── update_game.bat          # Rotina de atualização do jogo
```

## Onde encontrar cada sistema

| Área | Arquivo atual | Responsabilidade |
|---|---|---|
| Distribuição dos biomas | `src/biomes.rs` | Calcula os pesos dos cinco biomas em coordenadas globais. |
| Formações rochosas e montanhas | `src/generation/rocks.rs` | Gera formações individuais com categorias independentes, dimensões em células, probabilidade direta, contornos e preenchimento local. |
| Pedras isoladas | `src/generation/stones.rs` | Seleciona candidatos e prioridades determinísticas para pedras isoladas usando a densidade do bioma. |
| Árvores | `src/generation/trees.rs` | Gera candidatos determinísticos sem consultar rochas ou água; a composição do chunk resolve colisões depois. |
| Configurações de água | `src/generation/water.rs` | Define `WaterSettings`, valores padrão, mapeamento das seções por bioma e conversão dos parâmetros. |
| Sementes dos geradores | `src/generation/mod.rs` | Mantém sementes determinísticas separadas por sistema. |
| Geração e integração dos chunks | `src/main.rs` | Ainda concentra a orquestração dos geradores, a montagem dos dados dos chunks e a integração com o cache e os workers. |
| Lagos | `src/generation/lakes.rs` | Gera lagos e testa sua ocupação. |
| Rios | `src/generation/rivers.rs` | Gera rotas sem consultar lagos. Distâncias regionais e dimensões independentes, em células. |
| Composição dos elementos | `src/generation/composition.rs` | Combina máscaras de montanhas, água, pedras isoladas e candidatos a árvores, preservando as prioridades de ocupação. |
| Malhas e níveis de detalhe | `src/main.rs` | Construção das malhas e integração com a renderização ainda estão neste arquivo. |

## Organização desejada da geração

A refatoração está sendo feita gradualmente. A separação planejada é:

- **Biomas:** definem a distribuição do mundo e os pesos locais.
- **Rochas e montanhas:** gerador próprio, consultando as configurações do bioma.
- **Árvores:** gerador próprio, sem alterar os resultados de rochas ou água.
- **Rios:** gerador independente.
- **Lagos:** gerador independente de rios.
- **Composição:** etapa final que combina os resultados e resolve ocupações visuais.
- **Chunks e renderização:** continuam responsáveis por carregar, armazenar e exibir o resultado, sem reconstruir o sistema atual.

Os itens acima descrevem o destino da refatoração, não significam que todos os módulos já foram extraídos. Consulte a seção de estrutura para saber o que já existe de fato.

## Regras de manutenção

1. Preservar a geração determinística em coordenadas globais.
2. Manter sementes independentes para que mudanças em um gerador não alterem os sorteios dos outros.
3. Não permitir que ajustes de um bioma modifiquem as configurações dos demais.
4. Não acoplar os geradores de rios e lagos.
5. Manter a composição visual separada da decisão de geração dos elementos.
6. Preservar o sistema atual de chunks, workers, cache, LOD e renderização.
7. Evitar introduzir camadas ambientais ou parâmetros que não façam parte do escopo do projeto.

## Regras dos parâmetros (revisão em andamento)

- Probabilidades no menu: 0 a 100%, armazenadas internamente como frações quando aplicável. Zero nunca gera; 100% aceita toda oportunidade válida.
- Outros valores: sem máximos arbitrários, respeitando restrições matemáticas e de desempenho explícitas.
- Nenhum multiplicador exclusivo de bioma ou categoria; pequena, média e grande serão identificadores, não escalas implícitas.
- Árvores e pedras isoladas já usam diretamente a probabilidade do bioma dominante da posição, sem multiplicadores ou mistura com biomas vizinhos. A composição ainda resolve colisões e espaçamento.
- Água revisada: chances de 0 a 100%, dimensões em células, sem multiplicadores por bioma. Montanhas revisadas: três categorias com a mesma fórmula e parâmetros independentes.

A aba Geral de água serve como padrão para biomas sem configuração própria. Arquivos antigos de 6/8 campos são convertidos aproximadamente para o formato de 9 campos. Cruzamentos entre rios são filtrados por prioridade determinística, com junções próximas às extremidades permitidas pela regra geométrica anterior. A geração de lagos permanece independente. O custo estimado de busca é validado antes de aceitar configurações.

Montanhas: tamanho é diâmetro-base em células; distância é espaçamento regional; irregularidade, concentração e detalhamento são amplitudes em células. Categorias têm sementes distintas, não escalas implícitas. A migração de 45 campos antigos para 105 novos é aproximada; as escalas antigas não representavam dimensões reais. A antiga função de campo-base foi substituída por candidatos regionais, mantendo a interface de máscara com halo. A geração pode mudar visualmente e ainda requer teste de desempenho.

### Ocupação independente das montanhas

Cada categoria de cada bioma possui ocupação de 0 a 100%. Máscaras territoriais bilineares de escala comum (128 células) usam sementes independentes e limiares calibrados por quantis amostrados. A porcentagem indica território permitido aproximado, não cobertura de rocha. A caixa envolvente da formação precisa caber integralmente na máscara; a seleção conservadora pode reduzir a aceitação de formações maiores. Zero desativa a categoria e 100 não aplica máscara. O formato anterior de 105 valores é migrado para 120 valores, preservando os demais parâmetros e atribuindo ocupação de 100%. Combinações de tamanho e ocupação intermediária com mais de 4096 blocos estimados são rejeitadas explicitamente para proteger o desempenho.

### Intervalo de tamanho das montanhas

Cada categoria possui mínimo e máximo inteiros positivos inclusivos. Cada candidato sorteia seu diâmetro-base por semente própria; a busca usa o máximo e a geometria e ocupação usam o valor sorteado. Contornos e união podem alterar a extensão visual final. Formatos 105/120 migram para 135 valores com mínimo e máximo iguais ao tamanho antigo arredondado; tamanho zero desativa a chance. O limite numérico 16.777.216 decorre da precisão f32; o orçamento de busca permanece aplicável.

A grade de medição do Tab (15×15 células) é projetada do plano do chão para a tela após a renderização 3D, com a mesma escala da câmera vertical. Não sofre oclusão por elementos naturais e permanece alinhada à grade global, acompanhando o zoom.

### Geometria orgânica das montanhas

O formato individual usa distorção espacial, ruído multiescala assimétrico e ruído fino de contorno, sem três lóbulos fixos. Mesmo com irregularidade zero há variação natural. A componente ligada ao núcleo é preservada por conectividade de quatro vizinhos, e a máscara inteira é redimensionada por repetição de linhas/colunas para que sua maior dimensão horizontal seja exatamente o tamanho sorteado. A ocupação verifica o quadrado que envolve essa máscara. O preenchimento de cavidades de uma célula continua opcional. Formações que invadem a área inicial são rejeitadas por inteiro. Cada worker reutiliza máscaras por candidato e limpa o cache na troca de epoch; orçamento de 1.048.576 células por máscara e 2.097.152 células em cache por worker. O orçamento é validado no tamanho máximo ativo; não há redução silenciosa do tamanho. Montanhas sobrepostas podem formar conjuntos maiores. Configurações e sorteios de posição e tamanho permanecem os mesmos. A aparência e o custo de geração precisam ser testados no jogo.

### Menu Desempenho

A seção `performance` do arquivo unificado armazena seis controles: chunks integrados por frame (8), tarefas em voo (8), retenção fora da tela em segundos (5), limiar de zoom para LOD completo (0.45), limiar para LOD médio (0.18) e threads de geração (2). Os cinco primeiros aplicam imediatamente, sem regenerar o mundo; threads exigem reinício e são validadas pelo número de processadores lógicos disponíveis, com mínimo de capacidade para o padrão de duas threads. Os valores de zoom e os limites de chunks são independentes. O limite de integração é um teto e não garante que os workers forneçam tantos resultados a cada frame.

### Preferências do Debug

A seção `debug` do arquivo unificado guarda por chave as nove opções de indicadores (FPS, CPU, GPU, RAM, coordenadas X/Y, chunks, zoom e grid), além de visualização de biomas e de elementos naturais. Cada mudança é gravada automaticamente; chaves ausentes ou inválidas usam o padrão individual. As flags de visualização são carregadas antes dos workers. A visibilidade temporária do painel pelo Tab não é uma preferência do menu e continua independente.
