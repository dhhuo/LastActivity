# mesa/（虚拟机 / 远程桌面用的软件 OpenGL）

这里的 DLL 是第三方二进制，**不进版本库**，只在 Release 附件里分发（`LastActivityRS-<版本>-VM-mesa.zip`）。
需要自己重建时按下面的来源下载：

- 来源：<https://github.com/pal1000/mesa-dist-win/releases> → `mesa3d-26.3.3-release-msvc.7z`
- 取 `x64\opengl32.dll`、`x64\libgallium_wgl.dll`、`x64\dxil.dll` 放到本目录

程序启动时会探测 OpenGL：硬件 OpenGL ≥ 2.0 直接用显卡；只有 1.x（虚拟机 / 远程桌面）时
把自己复制进本目录并重新拉起，用 Mesa llvmpipe 纯软件渲染出界面。详见仓库根 README。
