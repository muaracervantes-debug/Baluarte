# Baluarte

Protótipo de jogo top-down desenvolvido em Rust com Macroquad. O projeto combina terreno e personagens 2D com elementos 3D decorativos planejados.

## Baixar e preparar no Windows

1. Instale o **Git**: https://git-scm.com/download/win
2. Instale o **Rust** (inclui o Cargo): https://rustup.rs/
3. Abra o Prompt de Comando ou PowerShell na pasta onde deseja guardar o projeto e execute:

   ```bash
   git clone --branch feature/ground-terrain --single-branch https://github.com/muaracervantes-debug/Baluarte.git
   ```

4. Entre na pasta `Baluarte`.

Na primeira execução, o Cargo baixa e compila as dependências automaticamente. É necessária conexão com a internet.

## Abrir o jogo

Dê dois cliques em **`run_game.bat`**. O script compila a versão otimizada e inicia o jogo. A primeira compilação pode demorar alguns minutos.

Alternativamente, no terminal:

```bash
cargo run --release
```

## Atualizar o projeto

Dê dois cliques em **`update_game.bat`**. O script baixa os commits mais recentes da branch `feature/ground-terrain`.

O atualizador exige que a cópia esteja nessa branch e interrompe a operação se detectar alterações locais não commitadas, para evitar sobrescrever seu trabalho. Faça backup ou commit das suas alterações antes de atualizar.

Depois, abra novamente `run_game.bat`.

## Controles

- **W, A, S, D**: movimentar o personagem
- **ESC**: pausar ou continuar
- **Roda do mouse**: aproximar ou afastar a câmera

## Estado atual

- Janela redimensionável
- Mundo 2D com limites
- Terreno de grama procedural em tiles, com variações de cor e detalhes
- Personagem provisório desenhado com formas
- Câmera que acompanha o personagem
- Zoom pela roda do mouse
- Overlay de pausa

## Desenvolvimento

O trabalho atual está na branch `feature/ground-terrain`. As novas funcionalidades são desenvolvidas em branches próprias e validadas pelo GitHub Actions antes de serem integradas à `main`.
