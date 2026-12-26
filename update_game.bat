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

echo.
echo Buscando as modificacoes mais recentes...
git fetch origin feature/ground-terrain
if errorlevel 1 (
    echo.
    echo Falha ao buscar atualizacoes. Verifique sua conexao.
    pause
    exit /b 1
)

echo.
echo Substituindo os arquivos locais pela versao do GitHub...
echo ATENCAO: alteracoes locais e arquivos nao rastreados serao descartados.
git reset --hard origin/feature/ground-terrain
if errorlevel 1 (
    echo.
    echo Falha ao substituir os arquivos locais.
    pause
    exit /b 1
)

git clean -fd
if errorlevel 1 (
    echo.
    echo Aviso: nao foi possivel remover todos os arquivos locais nao rastreados.
)

echo.
echo Atualizacao concluida. Abra run_game.bat para iniciar o jogo.
pause
endlocal
