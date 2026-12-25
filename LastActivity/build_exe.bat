@echo off
rem 重新打包桌面 exe（需要 Python + pyinstaller + pillow）
cd /d "%~dp0"
python -m PyInstaller --noconfirm --clean --onefile --windowed --name LastActivity --icon app.ico --version-file version_info.txt run.py || goto :err
copy /y "dist\LastActivity.exe" "%USERPROFILE%\Desktop\LastActivity.exe" >nul
echo 已完成：%USERPROFILE%\Desktop\LastActivity.exe
goto :eof
:err
echo 打包失败，请检查是否安装了 pyinstaller：python -m pip install pyinstaller
