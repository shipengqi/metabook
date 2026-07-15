import { useI18n } from '../../i18n';

interface StatusBarProps {
  totalDevices: number;
  connectedDevices: number;
  mirroringDevices: number;
  selectedDevices: number;
}

export default function StatusBar({ totalDevices, connectedDevices, mirroringDevices, selectedDevices }: StatusBarProps) {
  const { t } = useI18n();
  return (
    <div className="flex items-center gap-4 px-4 py-1.5 border-t border-zinc-700 bg-zinc-900 text-[11px] text-zinc-500">
      <Stat label={t('multi.statusBar.total')} value={totalDevices} />
      <Stat label={t('multi.statusBar.connected')} value={connectedDevices} color="text-primary" />
      <Stat label={t('multi.statusBar.mirroring')} value={mirroringDevices} color="text-green-400" />
      <Stat label={t('multi.statusBar.selected')} value={selectedDevices} color="text-yellow-400" />
    </div>
  );
}

function Stat({ label, value, color }: { label: string; value: number; color?: string }) {
  return (
    <span>
      {label}：<span className={`font-semibold ${color ?? 'text-zinc-300'}`}>{value}</span>
    </span>
  );
}
