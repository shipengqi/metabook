import React from 'react';
import { X } from 'lucide-react';
import { useI18n } from '../../i18n';

interface GroupNameModalProps {
  isOpen: boolean;
  mode: 'create' | 'rename';
  initialName: string;
  existingNames: string[];
  onSave: (name: string) => void;
  onClose: () => void;
}

export default function GroupNameModal({ isOpen, mode, initialName, existingNames, onSave, onClose }: GroupNameModalProps) {
  const [name, setName] = React.useState('');
  const { t } = useI18n();

  React.useEffect(() => {
    if (isOpen) setName(initialName);
  }, [isOpen, initialName]);

  if (!isOpen) return null;

  const trimmed = name.trim();
  const isDuplicate = trimmed.length > 0 && trimmed !== initialName && existingNames.includes(trimmed);
  const canSave = trimmed.length > 0 && !isDuplicate;

  const handleSave = () => {
    if (!canSave) return;
    onSave(trimmed);
    onClose();
  };

  const handleBackdropClick = (e: React.MouseEvent) => {
    if (e.target === e.currentTarget) onClose();
  };

  return (
    <div
      className="fixed inset-0 z-[300] flex items-center justify-center p-6"
      onClick={handleBackdropClick}
    >
      <div className="absolute inset-0 bg-black/60 backdrop-blur-md animate-in fade-in duration-300" />

      <div className="relative w-full max-w-xs bg-zinc-950/90 border border-zinc-700 rounded-2xl shadow-[0_20px_60px_-15px_rgba(0,0,0,0.7)] overflow-hidden animate-in zoom-in-95 fade-in duration-300 backdrop-blur-2xl">
        <div className="absolute top-0 left-0 right-0 h-[2px] bg-gradient-to-r from-transparent via-primary to-transparent opacity-40" />

        <div className="absolute top-4 right-4 z-10">
          <button
            onClick={onClose}
            className="p-1.5 rounded-xl text-zinc-500 hover:text-white hover:bg-white/5 transition-all active:scale-90"
          >
            <X size={16} />
          </button>
        </div>

        <div className="px-6 pt-6 pb-5">
          <h3 className="text-sm font-black uppercase tracking-tight text-white mb-4">
            {mode === 'create'
              ? t('multi.deviceGroupPanel.createGroupTitle')
              : t('multi.deviceGroupPanel.renameGroupTitle')}
          </h3>

          <input
            autoFocus
            className={`w-full text-sm bg-zinc-800 text-white px-3 py-2 rounded-xl border outline-none transition-colors placeholder:text-zinc-600 ${isDuplicate ? 'border-red-500 focus:border-red-500' : 'border-zinc-600 focus:border-primary'}`}
            placeholder={t('multi.deviceGroupPanel.groupNamePlaceholder')}
            value={name}
            onChange={e => setName(e.target.value)}
            onKeyDown={e => {
              if (e.key === 'Enter') handleSave();
              if (e.key === 'Escape') onClose();
            }}
          />
          {isDuplicate && (
            <p className="text-[11px] text-red-400 mt-1.5 px-1">
              {t('multi.deviceGroupPanel.groupNameDuplicate')}
            </p>
          )}

          <div className="flex gap-2 mt-4">
            <button
              onClick={onClose}
              className="flex-1 py-2 bg-zinc-900 border border-zinc-800 text-zinc-400 rounded-xl text-xs font-semibold transition-all hover:text-white active:scale-95"
            >
              {t('common.cancel')}
            </button>
            <button
              onClick={handleSave}
              disabled={!canSave}
              className="flex-1 py-2 bg-primary text-on-primary rounded-xl text-xs font-semibold transition-all active:scale-95 disabled:opacity-40 disabled:cursor-not-allowed shadow-[0_6px_20px_-4px_rgba(139,92,246,0.3)]"
            >
              {t('common.confirm')}
            </button>
          </div>
        </div>
      </div>
    </div>
  );
}
