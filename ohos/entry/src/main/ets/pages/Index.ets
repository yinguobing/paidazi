import { common } from '@kit.AbilityKit';
import { resourceManager } from '@kit.LocalizationKit';
import { fileIo } from '@kit.CoreFileKit';
import { window } from '@kit.ArkUI';
import { hilog } from '@kit.PerformanceAnalysisKit';

@Entry
@Component
struct Index {
  @State engineReady: boolean = false;
  @State bootText: string = '正在准备牌桌…';
  private filesDir: string = '';
  private logTimer: number = -1;
  private logLength: number = 0;

  aboutToAppear(): void {
    const context = this.getUIContext().getHostContext() as common.UIAbilityContext;
    if (context) {
      this.filesDir = context.filesDir;
      hilog.error(0x0000, 'PaidaziArk', 'filesDir=%{public}s', this.filesDir);
      this.watchLog();
      this.setupWindow(context).then(() => {
        this.prepareAssets(context).then(() => {
          this.engineReady = true;
        });
      }).catch(() => {
        this.engineReady = true;
      });
    }
  }

  aboutToDisappear(): void {
    if (this.logTimer >= 0) {
      clearInterval(this.logTimer);
      this.logTimer = -1;
    }
  }

  private async setupWindow(context: common.UIAbilityContext): Promise<void> {
    try {
      const mainWindow = await window.getLastWindow(context);
      try {
        await mainWindow.setWindowLayoutFullScreen(true);
        await mainWindow.setWindowSystemBarEnable([]);
      } catch (e) {
        hilog.error(0x0000, 'PaidaziArk', 'fullscreen failed: %{public}s', JSON.stringify(e));
      }
      try {
        await mainWindow.setWindowKeepScreenOn(true);
      } catch (e) {
        hilog.error(0x0000, 'PaidaziArk', 'keep screen on failed: %{public}s', JSON.stringify(e));
      }
      try {
        await mainWindow.maximize(
          window.MaximizePresentation.ENTER_IMMERSIVE_DISABLE_TITLE_AND_DOCK_HOVER);
      } catch {
      }
    } catch {
    }
  }

  // Mirror the native host log into hilog so hdc can read it.
  private watchLog(): void {
    this.logTimer = setInterval(() => {
      try {
        const text = fileIo.readTextSync(this.filesDir + '/paidazi.log');
        if (text.length > this.logLength) {
          const chunk = text.slice(this.logLength);
          this.logLength = text.length;
          for (const line of chunk.split('\n')) {
            if (line.length > 0) {
              hilog.error(0x0000, 'PaidaziNative', '%{public}s', line);
            }
          }
        } else if (text.length < this.logLength) {
          this.logLength = text.length;
        }
      } catch {
      }
    }, 300);
  }

  private async prepareAssets(context: common.UIAbilityContext): Promise<void> {
    const assetsDir = this.filesDir + '/assets';
    const marker = assetsDir + '/.ready';
    try {
      if (fileIo.accessSync(marker)) {
        return;
      }
    } catch {
    }
    hilog.error(0x0000, 'PaidaziArk', 'extracting assets to %{public}s', assetsDir);
    try {
      if (fileIo.accessSync(assetsDir)) {
        fileIo.rmdirSync(assetsDir);
      }
    } catch {
    }
    await this.extractRawDir(context.resourceManager, 'assets', assetsDir);
    const file = fileIo.openSync(marker,
      fileIo.OpenMode.CREATE | fileIo.OpenMode.WRITE_ONLY | fileIo.OpenMode.TRUNC);
    fileIo.closeSync(file);
    hilog.error(0x0000, 'PaidaziArk', 'assets ready');
  }

  private async extractRawDir(rm: resourceManager.ResourceManager, rawDir: string,
    outDir: string): Promise<void> {
    const entries = await rm.getRawFileList(rawDir);
    fileIo.mkdirSync(outDir, true);
    for (const name of entries) {
      const rawPath = rawDir + '/' + name;
      const outPath = outDir + '/' + name;
      let isDir = false;
      try {
        await rm.getRawFileList(rawPath);
        isDir = true;
      } catch {
        isDir = false;
      }
      if (isDir) {
        if (name === 'assets' || name === 'libs') {
          continue;
        }
        await this.extractRawDir(rm, rawPath, outPath);
      } else {
        const data = await rm.getRawFileContent(rawPath);
        const file = fileIo.openSync(outPath,
          fileIo.OpenMode.CREATE | fileIo.OpenMode.WRITE_ONLY | fileIo.OpenMode.TRUNC);
        fileIo.writeSync(file.fd, data.buffer.slice(data.byteOffset, data.byteOffset + data.byteLength));
        fileIo.closeSync(file);
      }
    }
  }

  build() {
    Stack() {
      if (this.engineReady) {
        XComponent({
          id: 'paidazi_surface',
          type: XComponentType.SURFACE,
          libraryname: 'paidazi_ohos'
        })
          // Render at half resolution and let ArkUI scale the surface back up:
          // the full 2880x1920 surface is fill-rate bound on the Maleoon GPU
          // (6-8 fps); 1440x960 reaches ~12 fps. Going down to 960x640 does not
          // help further (CPU-bound), so keep the sharper 1440x960.
          .width('50%')
          .height('50%')
          .scale({ x: 2, y: 2 })
          .focusable(true)
          .focusOnTouch(true)
          .onLoad(() => {
            hilog.error(0x0000, 'PaidaziArk', 'XComponent onLoad');
          })
      } else {
        Text(this.bootText)
          .fontSize(24)
          .fontColor('#C8CDD6')
      }
    }
    .width('100%')
    .height('100%')
    .backgroundColor('#000000')
  }
}
