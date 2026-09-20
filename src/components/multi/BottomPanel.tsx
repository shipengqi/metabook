import React from 'react';
import { Terminal, CodeXml, ChevronDown, ChevronUp } from 'lucide-react';
import ScriptPanel from './ScriptPanel';
import LogPanel from '../LogPanel';
import { useI18n } from '../../i18n';

interface BottomPanelProps {
  selectedDevices: Set<string>;
  onlineDevices: string[];
  scriptsDir: string;
  onScriptsDirChange: (dir: string) => void;
  logs: string[];
  onClearLogs: () => void;
  onAddLog: (msg: string) => void;
  onRunCommand: (cmd: string) => void;
  apiKeyValid: boolean;
}

export default function BottomPanel({
  selectedDevices,
  onlineDevices,
  scriptsDir,
  onScriptsDirChange,
  logs,
  onClearLogs,
  onAddLog,
  onRunCommand,
  apiKeyValid,
}: BottomPanelProps) {
  const { t } = useI18n();
  const [activeTab, setActiveTab] = React.useState<'script' | 'log'>('script');
  const [collapsed, setCollapsed] = React.useState(() => {
    const saved = localStorage.getItem('bottomPanel.collapsed');
    return saved === null ? true : saved === 'true';
  });

  const toggleCollapsed = () => {
    setCollapsed(v => {
      const next = !v;
      localStorage.setItem('bottomPanel.collapsed', String(next));
      return next;
    });
  };

  return (
    <div
      className="border-t border-zinc-800 glass flex flex-col flex-shrink-0 transition-all duration-200"
      style={{ height: collapsed ? 36 : 280 }}
    >
      {/* Tab bar */}
      <div className="flex items-center gap-0 px-2 border-b border-zinc-800/60 flex-shrink-0 h-9">
        <TabButton
          active={activeTab === 'script'}
          onClick={() => { setActiveTab('script'); if (collapsed) toggleCollapsed(); }}
          icon={<CodeXml size={11} />}
          label={t('multi.bottomPanel.scriptExecution')}
          testid="bottom-tab-script"
        />
        <TabButton
          active={activeTab === 'log'}
          onClick={() => { setActiveTab('log'); if (collapsed) toggleCollapsed(); }}
          icon={<Terminal size={11} />}
          label={t('multi.bottomPanel.systemLogs')}
          // data-testid literal ("bottom-tab-log") mirrors
          // e2e/helpers/testids.ts::testIds.bottomTabLog.
          testid="bottom-tab-log"
        />
        <div className="flex-1" />
        <button
          className="text-zinc-600 hover:text-zinc-400 transition-colors p-1"
          onClick={() => toggleCollapsed()}
          title={collapsed ? t('multi.bottomPanel.expand') : t('multi.bottomPanel.collapse')}
        >
          {collapsed ? <ChevronUp size={13} /> : <ChevronDown size={13} />}
        </button>
      </div>

      {/* Panel content */}
      {!collapsed && (
        <div className="flex-1 overflow-hidden">
          <div className={activeTab === 'script' ? 'h-full' : 'hidden'}>
            <ScriptPanel selectedDevices={selectedDevices} onlineDevices={onlineDevices} scriptsDir={scriptsDir} onScriptsDirChange={onScriptsDirChange} apiKeyValid={apiKeyValid} />
          </div>
          <div className={activeTab === 'log' ? 'h-full px-3 py-2' : 'hidden'}>
            <LogPanel
              logs={logs}
              onClear={onClearLogs}
              onAddLog={onAddLog}
              onRunCommand={onRunCommand}
            />
          </div>
        </div>
      )}
    </div>
  );
}

function TabButton({ active, onClick, icon, label, testid }: {
  active: boolean;
  onClick: () => void;
  icon: React.ReactNode;
  label: string;
  testid?: string;
}) {
  return (
    <button
      onClick={onClick}
      data-testid={testid}
      className={`flex items-center gap-1.5 px-3 h-full text-[10px] font-bold uppercase tracking-wider border-b-2 transition-all ${
        active
          ? 'border-primary text-primary'
          : 'border-transparent text-zinc-500 hover:text-zinc-300'
      }`}
    >
      {icon}
      {label}
    </button>
  );
}
