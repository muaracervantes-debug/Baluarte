# Baluarte

Protótipo de um jogo top-down desenvolvido em Rust com Macroquad. A direção visual combina chão, personagens e inimigos 2D com elementos 3D no cenário.

## Requisitos

- Rust (stable)
- Cargo

## Executar

```bash
cargo run
```

## Controles

- **WASD** ou **setas**: movimentar o personagem
- **+ / -**: aumentar ou diminuir o zoom
- **R**: reiniciar a posição e o zoom

## Estado atual

- Janela redimensionável
- Mundo 2D com limites
- Terreno de grama gerado proceduralmente por tiles, com variações de cor e detalhes decorativos
- Personagem provisório com movimentação normalizada
- Câmera que acompanha o personagem
- Zoom ajustável
- HUD com posição e FPS

## Próximos passos

1. Refinar o terreno com diferentes tipos de solo e transições.
2. Separar os sistemas em módulos.
3. Adicionar sprites e animações.
4. Implementar colisões e obstáculos.
5. Criar o sistema de mapa e chunks.
6. Adicionar elementos 3D ao cenário e mecânicas de jogo.
