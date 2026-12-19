import { window } from '@kit.ArkUI';
import { fileIo } from '@kit.CoreFileKit';
import { hilog } from '@kit.PerformanceAnalysisKit';

@Entry
@Component
struct Index {
  private filesDir: string = '';
  private logTimer: number = -1;
  private logLength: number = 0;

  aboutToAppear(): void {
    const context = this.getUIContext().getHostContext();
    if (context) {
      this.filesDir = context.filesDir;
      hilog.error(0x0000, 'PaidaziArk', 'filesDir=%{public}s', this.filesDir);
      window.getLastWindow(context).then((mainWindow: window.Window) => {
        try {
          mainWindow.maximize(
            window.MaximizePresentation.ENTER_IMMERSIVE_DISABLE_TITLE_AND_DOCK_HOVER)
            .catch(() => {
            });
        } catch {
        }
      }).catch(() => {
      });
      // Mirror the native host log into hilog so hdc can read it.
      this.logTimer = setInterval(() => {
        try {
          const text = fileIo.readTextSync(this.filesDir + '/paidazi.log');
          if (text.length !== this.logLength) {
            const chunk = text.slice(this.logLength);
            this.logLength = text.length;
            for (const line of chunk.split('\n')) {
              if (line.length > 0) {
                hilog.error(0x0000, 'PaidaziNative', '%{public}s', line);
              }
            }
          }
        } catch {
        }
      }, 300);
    }
  }

  aboutToDisappear(): void {
    if (this.logTimer >= 0) {
      clearInterval(this.logTimer);
      this.logTimer = -1;
    }
  }

  build() {
    Stack() {
      XComponent({
        id: 'paidazi_surface',
        type: XComponentType.SURFACE,
        libraryname: 'paidazi_ohos'
      })
        .width('100%')
        .height('100%')
        .focusable(true)
        .focusOnTouch(true)
        .onLoad(() => {
          hilog.error(0x0000, 'PaidaziArk', 'XComponent onLoad');
        })
    }
    .width('100%')
    .height('100%')
    // The XComponent native surface is composited below the ArkUI layer.
    .backgroundColor('#00000000')
  }
}
