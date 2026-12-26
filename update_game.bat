@echo off
setlocal
cd /d "%~dp0"
title Baluarte - Atualizador

if not exist ".git" (
    echo ERRO: Esta pasta nao e uma copia Git do projeto.
    echo Baixe o projeto seguindo as instrucoes do README.
    pause
    exit /b 1
)
where git >nul 2>nul
if errorlevel 1 (
    echo ERRO: Git nao encontrado.
    echo Instale o Git em https://git-scm.com/download/win
    pause
    exit /b 1
)

for /f %%B in ('git branch --show-current') do set CURRENT_BRANCH=%%B
if not "%CURRENT_BRANCH%"=="feature/ground-terrain" (
    echo ERRO: Branch atual: "%CURRENT_BRANCH%".
    echo A branch esperada e "feature/ground-terrain". Consulte o README para baixar a versao correta.
    pause
    exit /b 1
)

set "STATUS_FILE=%TEMP%\baluarte_git_status_%RANDOM%.txt"
git status --porcelain > "%STATUS_FILE%"
for %%A in ("%STATUS_FILE%") do if %%~zA GTR 0 (
    del "%STATUS_FILE%"
    echo ERRO: Ha alteracoes locais nesta pasta.
    echo Faca backup ou commit delas antes de atualizar.
    pause
    exit /b 1
)
del "%STATUS_FILE%"

echo Buscando as modificacoes mais recentes...
git pull --ff-only origin feature/ground-terrain
if errorlevel 1 (
    echo.
    echo Falha ao atualizar. Verifique sua conexao e o estado do repositorio.
    pause
    exit /b 1
)
echo.
echo Atualizacao concluida. Abra run_game.bat para iniciar o jogo.
pause
endlocal
