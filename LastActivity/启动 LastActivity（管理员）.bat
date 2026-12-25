@echo off
rem 以管理员身份启动：可额外读取 Prefetch 与 BAM/DAM（程序执行证据最硬的两类）
cd /d "%~dp0"
powershell -NoProfile -Command "Start-Process pythonw -ArgumentList 'run.py' -Verb RunAs -WorkingDirectory '%~dp0'"
