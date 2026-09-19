/**
 * Page Object for the app Header.
 *
 * Currently exposes only `versionPill` — the `killAdb` testid is
 * defined in `../helpers/testids.ts` but not yet applied to any
 * component. Add its getter here when a spec first needs it.
 *
 * Contract: keep this file free of instance state. Getters return
 * fresh WDIO chainable elements per call so specs remain independent.
 */
import { testIds } from '../helpers/testids';

class HeaderPage {
    get versionPill() {
        return $(`[data-testid="${testIds.appVersion}"]`);
    }
}

export default new HeaderPage();
