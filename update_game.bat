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

if "%TARGET_BRANCH%"=="" (
    echo ERRO: TARGET_BRANCH esta vazio.
    pause
    exit /b 1
)

echo.
echo Branch selecionada: %TARGET_BRANCH%
echo Buscando a branch no GitHub...

git fetch %REMOTE% "+refs/heads/%TARGET_BRANCH%:refs/remotes/%REMOTE%/%TARGET_BRANCH%"
if errorlevel 1 (
    echo.
    echo ERRO: Falha ao buscar a branch. Verifique o nome e a conexao.
    pause
    exit /b 1
)

rem Cria a branch local a partir do FETCH_HEAD e configura o tracking manualmente.
git show-ref --verify --quiet "refs/heads/%TARGET_BRANCH%"
if errorlevel 1 (
    git switch -c "%TARGET_BRANCH%" FETCH_HEAD
    if errorlevel 1 (
        echo.
        echo ERRO: Nao foi possivel criar a branch local.
        pause
        exit /b 1
    )
    git config "branch.%TARGET_BRANCH%.remote" "%REMOTE%"
    git config "branch.%TARGET_BRANCH%.merge" "refs/heads/%TARGET_BRANCH%"
) else (
    git switch "%TARGET_BRANCH%"
    if errorlevel 1 (
        echo.
        echo ERRO: Nao foi possivel mudar para a branch selecionada.
        echo Verifique se existem alteracoes locais.
        pause
        exit /b 1
    )
)

echo.
echo Atualizando a branch "%TARGET_BRANCH%"...
git pull --ff-only %REMOTE% "%TARGET_BRANCH%"
if errorlevel 1 (
    echo.
    echo ERRO: Nao foi possivel atualizar a branch automaticamente.
    echo Nenhuma alteracao local foi descartada por este script.
    pause
    exit /b 1
)

echo.
echo Atualizacao concluida na branch "%TARGET_BRANCH%".
echo Abra run_game.bat para iniciar o jogo.
pause
endlocal
