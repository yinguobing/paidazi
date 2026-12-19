import { AbilityConstant, ConfigurationConstant, UIAbility, Want } from '@kit.AbilityKit';
import { BusinessError } from '@kit.BasicServicesKit';
import { hilog } from '@kit.PerformanceAnalysisKit';
import { window } from '@kit.ArkUI';

const DOMAIN = 0x0000;

export default class EntryAbility extends UIAbility {
  onCreate(_want: Want, _launchParam: AbilityConstant.LaunchParam): void {
    try {
      this.context.getApplicationContext().setColorMode(ConfigurationConstant.ColorMode.COLOR_MODE_NOT_SET);
    } catch (err) {
      hilog.error(DOMAIN, 'Paidazi', 'Failed to set colorMode: %{public}s', JSON.stringify(err));
    }
    hilog.info(DOMAIN, 'Paidazi', '%{public}s', 'Ability onCreate');
  }

  onWindowStageCreate(windowStage: window.WindowStage): void {
    try {
      windowStage.getMainWindowSync().setWindowBackgroundColor('#00000000');
    } catch (err) {
      hilog.error(DOMAIN, 'Paidazi', 'Failed to set window background: %{public}s', JSON.stringify(err));
    }

    windowStage.loadContent('pages/Index', (err) => {
      if (err.code) {
        hilog.error(DOMAIN, 'Paidazi', 'Failed to load the content: %{public}s', JSON.stringify(err));
        return;
      }
      windowStage.getMainWindowSync().setWindowTitle('牌搭子').catch((error: BusinessError) => {
        hilog.error(DOMAIN, 'Paidazi', 'Failed to set the window title: %{public}s', error.message);
      });
    });
  }
}
