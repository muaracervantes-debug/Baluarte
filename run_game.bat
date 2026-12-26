@echo off
setlocal
cd /d "%~dp0"
title Baluarte - Iniciando

if not exist "Cargo.toml" (
    echo ERRO: Cargo.toml nao encontrado. Execute este arquivo na pasta principal do projeto.
    pause
    exit /b 1
)
where cargo >nul 2>nul
if errorlevel 1 (
    echo ERRO: Rust e Cargo nao encontrados.
    echo Instale o Rust em https://rustup.rs/ e abra este arquivo novamente.
    pause
    exit /b 1
)

echo Compilando e iniciando Baluarte...
echo Na primeira execucao, as dependencias serao baixadas automaticamente.
echo.
cargo run --release
if errorlevel 1 (
    echo.
    echo O jogo nao conseguiu iniciar. Confira as mensagens acima.
    pause
    exit /b 1
)
endlocal
