import { GithubIconIcon, Globe, Heart } from 'lucide-react';
import { useI18n } from '../i18n';

export default function Footer({ version }: { version: string }) {
    const { t } = useI18n();
    return (
        <footer className="w-full p-6 mt-4 glass border-t border-zinc-800 bg-zinc-900/80 backdrop-blur-md flex flex-col items-center justify-center space-y-4">
            <h3 className="text-xs font-black uppercase tracking-widest text-zinc-500">{t('footer.aboutMetabook')}</h3>

            <div className="flex gap-8">
                <a href="https://github.com/shipengqi" target="_blank" rel="noopener noreferrer" className="flex flex-col items-center gap-1 group">
                    <GithubIcon size={16} className="text-zinc-600 group-hover:text-white transition-colors" />
                    <span className="text-[9px] font-bold text-zinc-600 group-hover:text-white uppercase tracking-wider">{t('footer.github')}</span>
                </a>
                <a href="https://shipengqi.github.io" target="_blank" rel="noopener noreferrer" className="flex flex-col items-center gap-1 group">
                    <Globe size={16} className="text-zinc-600 group-hover:text-white transition-colors" />
                    <span className="text-[9px] font-bold text-zinc-600 group-hover:text-white uppercase tracking-wider">{t('footer.website')}</span>
                </a>
            </div>

            {/* Tech Attributions */}
            <div className="pt-2 flex flex-wrap justify-center gap-x-5 gap-y-1.5 opacity-40 hover:opacity-100 transition-opacity divide-x divide-zinc-800">
                <div className="flex items-center gap-1.5 pl-5 first:pl-0">
                    <span className="text-[8px] font-black uppercase text-zinc-500 tracking-tighter">{t('footer.core')}</span>
                    <a href="https://github.com/Genymobile/scrcpy" target="_blank" rel="noopener noreferrer" className="text-[9px] font-black text-zinc-400 hover:text-primary transition-colors hover:underline underline-offset-2">scrcpy</a>
                </div>
                <div className="flex items-center gap-1.5 pl-5">
                    <span className="text-[8px] font-black uppercase text-zinc-500 tracking-tighter">{t('footer.client')}</span>
                    <a href="https://tauri.app/" target="_blank" rel="noopener noreferrer" className="text-[9px] font-black text-zinc-400 hover:text-primary transition-colors hover:underline underline-offset-2">Tauri</a>
                </div>
                <div className="flex items-center gap-1.5 pl-5">
                    <span className="text-[8px] font-black uppercase text-zinc-500 tracking-tighter">{t('footer.ui')}</span>
                    <a href="https://react.dev/" target="_blank" rel="noopener noreferrer" className="text-[9px] font-black text-zinc-400 hover:text-primary transition-colors hover:underline underline-offset-2">React</a>
                </div>
                <div className="flex items-center gap-1.5 pl-5">
                    <span className="text-[8px] font-black uppercase text-zinc-500 tracking-tighter">{t('footer.assets')}</span>
                    <a href="https://lucide.dev/" target="_blank" rel="noopener noreferrer" className="text-[9px] font-black text-zinc-400 hover:text-primary transition-colors hover:underline underline-offset-2">Lucide</a>
                </div>
            </div>

            <div className="text-[10px] text-zinc-600 flex items-center gap-1 mt-2">
                {t('footer.appVersion', { version })} <Heart size={10} className="text-red-500 fill-red-500" /> {t('footer.byAuthor')}
            </div>
        </footer>
    );
}
