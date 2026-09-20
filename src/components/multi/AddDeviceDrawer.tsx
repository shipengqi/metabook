import React from 'react';
import { X, Smartphone, RefreshCw, Wifi, Usb } from 'lucide-react';
import { useI18n } from '../../i18n';
import { BtnTooltip } from '../Tooltip';

interface AddDeviceDrawerProps {
  isOpen: boolean;
  onClose: () => void;
  devices: string[];
  runningDevices: string[];
  isRefreshing: boolean;
  onRefresh: () => void;
  onConnect: (ip: string) => Promise<any>;
  onPair: (ip: string, code: string) => Promise<any>;
  isAutoConnect: boolean;
  onToggleAuto: (val: boolean) => void;
  historyDevices: string[];
  onClearHistory: () => void;
}

export default function AddDeviceDrawer({
  isOpen, onClose,
  devices, runningDevices,
  isRefreshing, onRefresh,
  onConnect, onPair,
  isAutoConnect, onToggleAuto,
  historyDevices, onClearHistory,
}: AddDeviceDrawerProps) {
  const { t } = useI18n();
  const [activeTab, setActiveTab] = React.useState<'usb' | 'wireless'>('wireless');
  const [connectIp, setConnectIp] = React.useState('');
  const [pairIp, setPairIp] = React.useState('');
  const [pairCode, setPairCode] = React.useState('');

  const handleConnect = async (ip: string) => {
    if (!ip) return;
    await onConnect(ip);
  };

  if (!isOpen) return null;

  return (
    <>
      {/* Backdrop */}
      <div
        className="fixed inset-0 z-40 bg-black/50 backdrop-blur-sm"
        onClick={onClose}
      />

      {/* Drawer */}
      <div className="fixed left-0 top-0 h-full w-80 z-50 glass border-r border-zinc-800 flex flex-col shadow-2xl animate-in slide-in-from-left duration-200">
        {/* Header */}
        <div className="flex items-center justify-between px-4 py-3 border-b border-zinc-800">
          <div className="flex items-center gap-2">
            <Smartphone size={14} className="text-primary" />
            <span className="text-[11px] font-black uppercase tracking-widest text-zinc-300">
              {t('sidebar.deviceHub')}
            </span>
          </div>
          <div className="flex items-center gap-2">
            <BtnTooltip text={t('sidebar.refresh')} placement="bottom">
              <button
                onClick={onRefresh}
                disabled={isRefreshing}
                className="text-zinc-500 hover:text-primary transition-colors disabled:opacity-50"
              >
                <RefreshCw size={13} className={isRefreshing ? 'animate-spin' : ''} />
              </button>
            </BtnTooltip>
            {/* data-testid literal ("add-device-close") mirrors
                e2e/helpers/testids.ts::testIds.addDeviceClose. Specs
                need to close the drawer before interacting with the
                bottom panel — the drawer's backdrop overlay
                (z-40 fixed inset-0) covers the log tab. */}
            <button data-testid="add-device-close" onClick={onClose} className="text-zinc-500 hover:text-white transition-colors">
              <X size={16} />
            </button>
          </div>
        </div>

        {/* Device list */}
        <div className="px-4 py-2 border-b border-zinc-800 max-h-40 overflow-y-auto custom-scrollbar">
          {devices.length === 0 ? (
            <div className="text-[10px] text-zinc-600 italic py-3 text-center">
              {t('sidebar.noDevicesDetected')}
            </div>
          ) : (
            devices.map(d => {
              const isRunning = runningDevices.includes(d);
              const isWifi = d.includes('.') || d.includes(':');
              return (
                <div key={d} className="flex items-center gap-2 py-1.5 border-b border-zinc-800/40 last:border-0">
                  <div className="flex items-center gap-1">
                    {isWifi ? <Wifi size={10} className="text-primary" /> : <Usb size={10} className="text-zinc-400" />}
                  </div>
                  <span className="text-[10px] text-zinc-300 font-mono flex-1 truncate">{d}</span>
                  {isRunning && (
                    <span className="text-[8px] text-emerald-400 font-black uppercase">{t('sidebar.live')}</span>
                  )}
                </div>
              );
            })
          )}
        </div>

        {/* Tabs */}
        <div className="px-4 pt-3">
          <div className="bg-black/40 p-1 rounded-lg flex gap-1 border border-zinc-800/50">
            <button
              onClick={() => setActiveTab('usb')}
              className={`flex-1 py-1.5 text-[9px] font-black uppercase tracking-widest flex items-center justify-center gap-1.5 rounded-md transition-all ${activeTab === 'usb' ? 'bg-primary text-on-primary shadow-lg' : 'text-zinc-500 hover:text-zinc-300'}`}
            >
              <Usb size={10} /> {t('sidebar.usb')}
            </button>
            <button
              onClick={() => setActiveTab('wireless')}
              className={`flex-1 py-1.5 text-[9px] font-black uppercase tracking-widest flex items-center justify-center gap-1.5 rounded-md transition-all ${activeTab === 'wireless' ? 'bg-primary text-on-primary shadow-lg' : 'text-zinc-500 hover:text-zinc-300'}`}
            >
              <Wifi size={10} /> {t('sidebar.wireless')}
            </button>
          </div>
        </div>

        {/* Tab content */}
        <div className="flex-1 overflow-y-auto px-4 py-3 space-y-4 custom-scrollbar">
          {activeTab === 'usb' && (
            <div className="bg-primary/5 border border-primary/20 rounded-lg p-3 space-y-1.5">
              <div className="flex items-center gap-2">
                <div className="w-1 h-1 bg-primary rounded-full" />
                <span className="text-[9px] font-black uppercase text-primary tracking-widest">{t('sidebar.usbSetupTip')}</span>
              </div>
              <p className="text-[10px] text-zinc-500 leading-relaxed font-medium">
                {t('sidebar.usbSetupTipTextBefore')} <span className="text-zinc-300 underline decoration-primary/30 decoration-dashed">{t('sidebar.usbSetupTipDeveloperOptions')}</span> {t('sidebar.usbSetupTipAnd')} <span className="text-zinc-300 underline decoration-primary/30 decoration-dashed">{t('sidebar.usbSetupTipUsbDebugging')}</span> {t('sidebar.usbSetupTipTextAfter')}
              </p>
            </div>
          )}

          {activeTab === 'wireless' && (
            <div className="space-y-4">
              <div className="bg-primary/5 border border-primary/20 rounded-lg p-3 space-y-1.5">
                <div className="flex items-center gap-2">
                  <div className="w-1 h-1 bg-primary rounded-full" />
                  <span className="text-[9px] font-black uppercase text-primary tracking-widest">{t('sidebar.wirelessSetupTip')}</span>
                </div>
                <p className="text-[10px] text-zinc-500 leading-relaxed font-medium">
                  {t('sidebar.wirelessSetupTipTextBefore')} <span className="text-zinc-300 underline decoration-primary/30 decoration-dashed">{t('sidebar.wirelessSetupTipSameWifi')}</span> {t('sidebar.wirelessSetupTipAnd')} <span className="text-zinc-300 underline decoration-primary/30 decoration-dashed">{t('sidebar.wirelessSetupTipWirelessDebugging')}</span>{t('sidebar.wirelessSetupTipTextAfter')}
                </p>
              </div>

              {/* IP Connect */}
              <div className="space-y-2">
                <div className="flex items-center justify-between border-b border-zinc-800/50 pb-1.5">
                  <span className="text-[9px] font-black uppercase text-zinc-500 tracking-widest">{t('sidebar.ipConnect')}</span>
                  <div className="flex items-center gap-2 cursor-pointer group" onClick={() => onToggleAuto(!isAutoConnect)}>
                    <div className={`w-3 h-3 rounded-[2px] border flex items-center justify-center transition-colors ${isAutoConnect ? 'bg-primary border-primary' : 'border-zinc-700 group-hover:border-zinc-500'}`}>
                      {isAutoConnect && <div className="w-1.5 h-1.5 bg-black rounded-[0.5px]" />}
                    </div>
                    <span className="text-[9px] font-black text-zinc-500 uppercase tracking-tighter">{t('sidebar.auto')}</span>
                  </div>
                </div>
                <div className="flex gap-2">
                  <div className="relative flex-1">
                    <Wifi size={10} className="absolute left-2.5 top-1/2 -translate-y-1/2 text-zinc-600" />
                    {/* data-testid literals ("connect-ip-input" /
                        "connect-btn") mirror e2e/helpers/testids.ts
                        ::testIds.connectIpInput / .connectBtn. */}
                    <input
                      type="text"
                      data-testid="connect-ip-input"
                      placeholder={t('sidebar.ipPlaceholder')}
                      value={connectIp}
                      onChange={e => setConnectIp(e.target.value)}
                      onKeyDown={e => e.key === 'Enter' && handleConnect(connectIp)}
                      className="w-full bg-black/40 border border-zinc-800 rounded-lg pl-7 pr-3 py-1.5 text-xs text-zinc-200 focus:border-primary/40 transition-all outline-none"
                    />
                  </div>
                  <button
                    data-testid="connect-btn"
                    onClick={() => handleConnect(connectIp)}
                    disabled={isRefreshing}
                    className="px-4 bg-zinc-800 hover:bg-primary text-zinc-400 hover:text-on-primary rounded-lg text-[10px] font-black uppercase transition-all active:scale-95 disabled:opacity-50"
                  >
                    {isRefreshing ? t('sidebar.connecting') : t('sidebar.connect')}
                  </button>
                </div>
              </div>

              {/* History */}
              {historyDevices.length > 0 && (
                <div className="space-y-2">
                  <div className="flex items-center justify-between border-b border-zinc-800/50 pb-1.5">
                    <span className="text-[9px] font-black uppercase text-primary/60 tracking-widest">{t('sidebar.recentDevices')}</span>
                    <button onClick={onClearHistory} className="text-[9px] text-zinc-600 hover:text-red-400 font-bold uppercase tracking-tighter transition-colors">
                      {t('sidebar.clear')}
                    </button>
                  </div>
                  {historyDevices.map((ip, idx) => (
                    <button
                      key={idx}
                      onClick={() => { setConnectIp(ip); handleConnect(ip); }}
                      className="w-full flex items-center justify-between p-2 rounded-lg bg-zinc-800/20 border border-zinc-800/50 hover:bg-zinc-800/50 hover:border-zinc-700 transition-all group"
                    >
                      <div className="flex items-center gap-2">
                        <Wifi size={10} className="text-zinc-500 group-hover:text-zinc-300" />
                        <span className="text-[10px] font-bold text-zinc-400 group-hover:text-zinc-200">{ip}</span>
                      </div>
                      <span className="text-[8px] text-primary opacity-0 group-hover:opacity-100 uppercase font-black tracking-tighter">{t('sidebar.connect')}</span>
                    </button>
                  ))}
                </div>
              )}

              {/* Pairing */}
              <div className="space-y-2">
                <span className="text-[9px] font-black uppercase text-zinc-500 tracking-widest border-b border-zinc-800/50 block pb-1.5">{t('sidebar.pairDeviceTitle')}</span>
                <div className="grid grid-cols-2 gap-2">
                  {/* data-testid literals ("pair-ip-input" /
                      "pair-code-input" / "pair-btn") mirror
                      e2e/helpers/testids.ts::testIds.pairIpInput /
                      .pairCodeInput / .pairBtn. */}
                  <input
                    type="text"
                    data-testid="pair-ip-input"
                    placeholder={t('sidebar.ipPortPlaceholder')}
                    value={pairIp}
                    onChange={e => setPairIp(e.target.value)}
                    className="bg-black/40 border border-zinc-800 rounded-lg px-2.5 py-1.5 text-xs text-zinc-200 focus:border-primary/40 transition-all outline-none"
                  />
                  <input
                    type="text"
                    data-testid="pair-code-input"
                    placeholder={t('sidebar.pairingCodePlaceholder')}
                    value={pairCode}
                    onChange={e => setPairCode(e.target.value)}
                    className={`bg-black/40 border rounded-lg px-2.5 py-1.5 text-xs text-zinc-200 transition-all outline-none ${pairIp ? 'border-amber-400/50 focus:border-amber-400' : 'border-zinc-800 focus:border-primary/40'}`}
                  />
                </div>
                <button
                  data-testid="pair-btn"
                  onClick={async () => {
                    if (!pairIp || !pairCode || isRefreshing) return;
                    const res = await onPair(pairIp, pairCode);
                    if (res?.success) {
                      const ipOnly = pairIp.split(':')[0];
                      const target = ipOnly + ':5555';
                      setConnectIp(target);
                      setPairCode('');
                      handleConnect(target);
                    }
                  }}
                  disabled={isRefreshing || !pairIp || !pairCode}
                  className="w-full py-1.5 border border-zinc-800 hover:border-primary/50 hover:bg-primary/5 text-zinc-500 hover:text-primary rounded-lg text-[10px] font-black uppercase transition-all active:scale-[0.98] disabled:opacity-50 disabled:cursor-not-allowed"
                >
                  {isRefreshing ? t('sidebar.synchronizing') : t('sidebar.startPairing')}
                </button>
              </div>
            </div>
          )}
        </div>

      </div>
    </>
  );
}
