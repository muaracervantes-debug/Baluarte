@echo off
setlocal
cd /d "%~dp0"
title Baluarte - Atualizador

rem ============================================================
rem ALTERE SOMENTE ESTA LINHA PARA ESCOLHER A BRANCH DO PROJETO
set "TARGET_BRANCH=feature/procedural-lakes-rivers"
rem ============================================================

set "REMOTE=origin"

if not exist ".git" (
    echo.
    echo [ERRO]: Esta pasta nao e uma copia Git do projeto.
    echo Baixe o projeto seguindo as instrucoes do README.
    pause
    exit /b 1
)

where git >nul 2>nul
if errorlevel 1 (
    echo.
    echo [ERRO]: Git nao encontrado.
    echo Instale o Git em https://git-scm.com/download/win
    pause
    exit /b 1
)

if "%TARGET_BRANCH%"=="" (
    echo.
    echo [ERRO]: TARGET_BRANCH esta vazio. Informe uma branch no inicio deste arquivo.
    pause
    exit /b 1
)

echo.
echo Branch selecionada: %TARGET_BRANCH%
echo.
echo Buscando a branch no GitHub...

git ls-remote --exit-code --heads %REMOTE% "%TARGET_BRANCH%" >nul 2>nul
if errorlevel 1 (
    echo.
    echo [ERRO]: A branch "%TARGET_BRANCH%" nao foi encontrada em %REMOTE%.
    echo Confira o nome da branch no inicio deste arquivo.
    pause
    exit /b 1
)

git fetch %REMOTE% "+refs/heads/%TARGET_BRANCH%:refs/remotes/%REMOTE%/%TARGET_BRANCH%"
if errorlevel 1 (
    echo.
    echo [ERRO]: Falha ao buscar a branch. Verifique sua conexao.
    pause
    exit /b 1
)

rem Se a branch ainda nao existir localmente, cria uma branch rastreando origin.
git show-ref --verify --quiet "refs/heads/%TARGET_BRANCH%"
if errorlevel 1 (
    git switch --track -c "%TARGET_BRANCH%" "%REMOTE%/%TARGET_BRANCH%"
) else (
    git switch "%TARGET_BRANCH%"
)
if errorlevel 1 (
    echo.
    echo [ERRO]: Nao foi possivel mudar para "%TARGET_BRANCH%".
    echo Verifique se existem alteracoes locais que impedem a troca de branch.
    pause
    exit /b 1
)

echo.
echo Atualizando a branch "%TARGET_BRANCH%"...
git pull --ff-only %REMOTE% "%TARGET_BRANCH%"
echo.
if errorlevel 1 (
    echo.
    echo [ERRO]: Nao foi possivel atualizar a branch automaticamente.
    echo Nenhuma alteracao local foi descartada por este script.
    pause
    exit /b 1
)

echo.
echo Atualizacao concluida na branch "%TARGET_BRANCH%".
echo Abra run_game.bat para iniciar o jogo.
echo.
pause
endlocal
