import { useState, useEffect, useRef } from 'react';
import { ChevronDown, Keyboard, Mouse } from 'lucide-react';
import { ScrcpyConfig } from '../../hooks/useScrcpy';
import Tooltip from '../Tooltip';
import { useI18n } from '../../i18n';

interface ControlPanelProps {
    config: ScrcpyConfig;
    setConfig: (c: ScrcpyConfig) => void;
    isRunning: boolean;
}

const BitrateControl = ({ label, value, onChange }: { label: string, value: number, onChange: (val: number) => void }) => {
    const [localValue, setLocalValue] = useState(value);

    // Sync from parent if parent changes externally (e.g. preset load)
    useEffect(() => {
        setLocalValue(value);
    }, [value]);

    return (
        <div className="space-y-1">
            <div className="flex justify-between items-center h-4">
                <label className="text-[9px] font-black text-zinc-500 uppercase tracking-widest">{label}</label>
                <span className="text-[10px] font-black text-primary tabular-nums">{localValue}M</span>
            </div>
            <input
                type="range"
                min="1"
                max="50"
                value={localValue}
                onChange={(e) => setLocalValue(parseInt(e.target.value))}
                onMouseUp={() => onChange(localValue)}
                onTouchEnd={() => onChange(localValue)}
                className="w-full h-1 accent-primary bg-zinc-800 rounded-full appearance-none cursor-pointer hover:bg-zinc-700 transition-colors"
            />
        </div>
    );
};

export default function ControlPanel({
    config,
    setConfig,
    isRunning,
}: ControlPanelProps) {
    const { t } = useI18n();

    const handleChange = (field: keyof ScrcpyConfig, value: any) => {
        setConfig({ ...config, [field]: value });
    };

    const CustomSelect = ({ value, onChange, options, label, disabled = false }: { value: any, onChange: (val: any) => void, options: { value: any, label: string }[], label?: string, disabled?: boolean }) => {
        const [isOpen, setIsOpen] = useState(false);
        const containerRef = useRef<HTMLDivElement>(null);

        useEffect(() => {
            const handleClickOutside = (event: MouseEvent) => {
                if (containerRef.current && !containerRef.current.contains(event.target as Node)) {
                    setIsOpen(false);
                }
            };
            if (isOpen) document.addEventListener('mousedown', handleClickOutside);
            return () => document.removeEventListener('mousedown', handleClickOutside);
        }, [isOpen]);

        useEffect(() => {
            if (disabled) setIsOpen(false);
        }, [disabled]);

        const selectedOption = options.find(opt => opt.value === value) || { value, label: t('controlPanel.custom') };

        return (
            <div className={`relative ${disabled ? 'opacity-40 pointer-events-none' : ''}`} ref={containerRef}>
                {label && <label className="text-[9px] font-black text-zinc-500 uppercase tracking-tighter mb-1 block">{label}</label>}
                <button
                    onClick={() => setIsOpen(!isOpen)}
                    disabled={disabled}
                    className="w-full bg-zinc-950 border border-zinc-800 rounded-md px-2 py-1.5 text-[11px] text-zinc-300 flex items-center justify-between hover:border-primary/60 hover:bg-black transition-all group"
                >
                    <span className="truncate">{selectedOption?.label}</span>
                    <ChevronDown size={14} className={`text-zinc-500 group-hover:text-primary transition-transform duration-200 ${isOpen ? 'rotate-180' : ''}`} />
                </button>

                {isOpen && (
                    <div className="absolute top-full left-0 right-0 mt-1 bg-zinc-950 border border-zinc-800 rounded-md shadow-2xl z-[100] py-1 overflow-hidden animate-in fade-in zoom-in-95 duration-100 backdrop-blur-xl">
                        {options.map((opt) => (
                            <div
                                key={opt.value}
                                onClick={() => {
                                    onChange(opt.value);
                                    setIsOpen(false);
                                }}
                                className={`px-2 py-1.5 text-[11px] cursor-pointer transition-colors ${opt.value === value ? 'bg-primary/20 text-primary font-bold' : 'text-zinc-400 hover:bg-primary hover:text-on-primary font-medium'}`}
                            >
                                {opt.label}
                            </div>
                        ))}
                    </div>
                )}
            </div>
        );
    };

    return (
        <main className="lg:col-span-6 space-y-4">
            <div className="glass p-3.5 rounded-xl space-y-3 transition-all duration-300 border border-zinc-800 bg-zinc-900/40 backdrop-blur-md relative z-20">
                <div className="flex justify-between items-center border-b border-zinc-800/60 pb-1.5 mb-1">
                    <div className="flex items-center gap-3">
                        <h2 className="text-[11px] font-black uppercase text-zinc-400 tracking-widest">{t('controlPanel.engineConfiguration')}</h2>
                        <span className={`text-[8px] font-bold uppercase px-1.5 py-0.5 rounded border ${isRunning ? 'bg-emerald-500/10 text-emerald-400 border-emerald-500/20' : 'bg-zinc-800/30 text-zinc-600 border-zinc-700/30'}`}>
                            {isRunning ? t('controlPanel.active') : t('controlPanel.ready')}
                        </span>
                    </div>
                </div>

                <div className="space-y-2.5 relative z-30">
                    {/* HID Input section */}
                    <div className="space-y-3 p-3 rounded-xl border border-zinc-800 bg-zinc-950/20">
                        <div className="flex items-center gap-2 mb-0.5">
                            <Keyboard size={12} className="text-primary" />
                            <span className="text-[9px] font-black uppercase text-zinc-400 tracking-widest">{t('controlPanel.inputEnhancements')}</span>
                        </div>
                        <p className="text-[8px] text-zinc-500 leading-relaxed mb-1">
                            {t('controlPanel.inputEnhancementsDescription')}
                        </p>

                        <div className="grid grid-cols-1 gap-3">
                            {/* HID Keyboard */}
                            <Tooltip text={t('controlPanel.hidKeyboardTooltip')}>
                                <div
                                    className={`flex items-start gap-3 cursor-pointer group ${isRunning ? 'opacity-40 pointer-events-none' : ''}`}
                                    onClick={() => handleChange('hidKeyboard', !config.hidKeyboard)}
                                >
                                    <div className={`mt-0.5 w-3.5 h-3.5 rounded border flex items-center justify-center transition-colors ${config.hidKeyboard ? 'bg-primary border-primary' : 'border-zinc-700 group-hover:border-primary'}`}>
                                        {config.hidKeyboard && <div className="w-1.5 h-1.5 bg-black rounded-[1px]" />}
                                    </div>
                                    <div className="flex flex-col">
                                        <div className="flex items-center gap-1.5">
                                            <Keyboard size={10} className={config.hidKeyboard ? 'text-primary' : 'text-zinc-500'} />
                                            <span className="text-[10px] font-bold uppercase text-zinc-300 tracking-wide group-hover:text-primary">{t('controlPanel.hidKeyboard')}</span>
                                        </div>
                                    </div>
                                </div>
                            </Tooltip>

                            {/* HID Mouse */}
                            <Tooltip text={t('controlPanel.hidMouseTooltip')}>
                                <div
                                    className={`flex items-start gap-3 cursor-pointer group ${isRunning ? 'opacity-40 pointer-events-none' : ''}`}
                                    onClick={() => handleChange('hidMouse', !config.hidMouse)}
                                >
                                    <div className={`mt-0.5 w-3.5 h-3.5 rounded border flex items-center justify-center transition-colors ${config.hidMouse ? 'bg-primary border-primary' : 'border-zinc-700 group-hover:border-primary'}`}>
                                        {config.hidMouse && <div className="w-1.5 h-1.5 bg-black rounded-[1px]" />}
                                    </div>
                                    <div className="flex flex-col">
                                        <div className="flex items-center gap-1.5">
                                            <Mouse size={10} className={config.hidMouse ? 'text-primary' : 'text-zinc-500'} />
                                            <span className="text-[10px] font-bold uppercase text-zinc-300 tracking-wide group-hover:text-primary">{t('controlPanel.hidMouse')}</span>
                                        </div>
                                    </div>
                                </div>
                            </Tooltip>
                        </div>
                    </div>

                    {/* Performance settings */}
                    <div className={`space-y-2.5 pt-0.5 transition-all duration-300 ${isRunning ? 'opacity-40 pointer-events-none' : ''}`}>
                        {/* TODO: rotation config is hidden until stream reconfiguration is supported.
                            Currently DeviceControlWindow reuses an existing stream started by DeviceCard,
                            so rotation changes have no effect. Re-enable once reconfigure_stream is implemented. */}
                        <div className="grid grid-cols-2 gap-2">
                            <CustomSelect
                                label={t('controlPanel.resolution')}
                                value={config.res || "0"}
                                onChange={(val) => handleChange('res', val)}
                                options={[
                                    { value: "0", label: t('controlPanel.resolutionOriginal') },
                                    { value: "3840", label: "4K" },
                                    { value: "2560", label: "2K" },
                                    { value: "1920", label: "1080p" },
                                    { value: "1600", label: "900p" },
                                    { value: "1280", label: "720p" },
                                    { value: "1024", label: "576p" },
                                    { value: "800", label: "480p" },
                                ]}
                            />
                            <CustomSelect
                                label={t('controlPanel.fps')}
                                value={config.fps === undefined || config.fps === null ? 0 : config.fps}
                                onChange={(val) => handleChange('fps', parseInt(val) === 0 ? undefined : parseInt(val))}
                                options={[
                                    { value: 0, label: t('controlPanel.rendererAuto') || "Auto" },
                                    { value: 10, label: "10" },
                                    { value: 15, label: "15" },
                                    { value: 30, label: "30" },
                                    { value: 60, label: "60" },
                                    { value: 90, label: "90" },
                                    { value: 120, label: "120" },
                                ]}
                            />
                            {/* TODO: re-enable rotation select when reconfigure_stream is implemented
                            <CustomSelect
                                label={t('controlPanel.rotation')}
                                value={config.rotation || "0"}
                                onChange={(val) => handleChange('rotation', val)}
                                options={[
                                    { value: "0", label: "0°" },
                                    { value: "270", label: "-90°" },
                                    { value: "90", label: "+90°" },
                                    { value: "180", label: "180°" },
                                ]}
                            /> */}
                        </div>
                        <BitrateControl
                            label={t('controlPanel.bitrate')}
                            value={config.bitrate || 8}
                            onChange={(v) => handleChange('bitrate', v)}
                        />
                    </div>
                </div>
            </div>
        </main>
    );
}
