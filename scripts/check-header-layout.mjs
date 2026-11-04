import { spawn } from 'node:child_process';
import { readFile, writeFile, mkdtemp, readdir, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { createServer } from 'vite';
import React from 'react';
import { renderToStaticMarkup } from 'react-dom/server';

// Real Header + built CSS: jsdom cannot detect asymmetric centering or collisions.
// Run npm run build first. CHROME_BIN supports Chrome/Chromium on other platforms.
const root = fileURLToPath(new URL('../', import.meta.url));
const states = ['unconfigured', 'unchecked', 'valid', 'invalid', 'network_error', 'service_error', 'config_error', 'checking', 'storage', 'unknown'];
const output = await mkdtemp(join(tmpdir(), 'metabook-header-layout-'));
const profile = join(output, 'chrome');
const vite = await createServer({ root, server: { middlewareMode: true, hmr: false, ws: false }, appType: 'custom' });
try {
 const { default: Header } = await vite.ssrLoadModule('/src/components/Header.tsx');
 const { I18nProvider } = await vite.ssrLoadModule('/src/i18n/index.tsx');
 const cssFile = (await readdir(join(root, 'dist/assets'))).find(name => name.endsWith('.css'));
 const css = await readFile(join(root, 'dist/assets', cssFile), 'utf8');
 const variants = {};
 for (const locale of ['zh-CN', 'en']) for (const validation of states) for (const found of [true, false, 'downloading']) {
  const configured = !['unconfigured', 'checking', 'storage', 'unknown'].includes(validation);
  const props = { currentTheme: 'ultraviolet', colorMode: 'system', binaryStatus: { found: found === true, message: 'Not installed' }, isDownloading: found === 'downloading', downloadProgress: 42, version: '5.7.3', apiKey: { state: { configured, storage: configured ? 'system' : 'none', validation: configured ? validation : 'unconfigured', lastValidatedAt: null, revision: 0 }, busy: validation === 'checking', error: ['storage', 'unknown'].includes(validation) ? validation : null } };
  variants[locale + '/' + validation + '/' + found] = renderToStaticMarkup(React.createElement(I18nProvider, { initialLocale: locale }, React.createElement(Header, props)));
 }
 await writeFile(join(output, 'header.html'), '<!doctype html><html data-mode="light" data-theme="ultraviolet"><head><meta charset="utf-8"><style>' + css + '</style></head><body><main id="fixture">' + variants['zh-CN/unconfigured/true'] + '</main><script>window.variants=' + JSON.stringify(variants) + '</script></body></html>');
} finally { await vite.close(); }
const chrome = spawn(process.env.CHROME_BIN || '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome', ['--headless','--disable-gpu','--no-first-run','--no-default-browser-check','--disable-background-networking','--remote-debugging-port=0','--user-data-dir=' + profile, pathToFileURL(join(output, 'header.html')).href], { stdio: 'ignore' });
let launchError;
chrome.on('error', error => { launchError = error; });
const delay = ms => new Promise(resolve => setTimeout(resolve, ms));
let socket;
try {
 let port;
 for (let i=0;i<100;i++) { if (launchError) throw launchError; try { port = (await readFile(profile + '/DevToolsActivePort','utf8')).split(String.fromCharCode(10))[0]; break; } catch { await delay(100); } }
 if (!port) throw new Error('Browser did not start');
 const pages = await (await fetch('http://127.0.0.1:' + port + '/json/list')).json();
 const page = pages.find(page => page.type === 'page');
 socket = new WebSocket(page.webSocketDebuggerUrl);
 await new Promise((resolve,reject) => { socket.onopen = resolve; socket.onerror = reject; });
 let seq=0; const pending=new Map();
 socket.onmessage = ({data}) => { const message = JSON.parse(data); if(message.id) { const entry=pending.get(message.id); pending.delete(message.id); message.error ? entry.reject(new Error(JSON.stringify(message.error))) : entry.resolve(message.result); } };
 const cdp = (method,params={}) => new Promise((resolve,reject) => { const id=++seq; pending.set(id,{resolve,reject}); socket.send(JSON.stringify({id,method,params})); });
 const evaluate = async expression => { const result = await cdp('Runtime.evaluate',{expression,returnByValue:true,awaitPromise:true}); if(result.exceptionDetails) throw new Error(JSON.stringify(result.exceptionDetails)); return result.result.value; };
 await cdp('Page.enable');
 await evaluate('new Promise(resolve => { if(document.readyState === "complete") resolve(); else window.addEventListener("load",resolve,{once:true}); })');
 const results=[];
 for (const width of [320,480,767,768,900,1024,1199,1200,1279,1280,1343,1344,1440,1600,1920]) {
  await cdp('Emulation.setDeviceMetricsOverride',{width,height:720,deviceScaleFactor:1,mobile:false});
  for (const mode of ['light', 'dark']) for (const locale of ['zh-CN','en']) for (const found of [true,false,'downloading']) for (const validation of states) {
   await evaluate('document.documentElement.dataset.mode=' + JSON.stringify(mode) + '; document.getElementById("fixture").innerHTML=window.variants[' + JSON.stringify(locale + '/' + validation + '/' + found) + ']');
   const metrics = await evaluate('(() => { const header=document.querySelector("header");const api=header.querySelector("[data-testid=api-key-manage]");const language=header.querySelector("button[title=语言],button[title=Language]") || [...header.querySelectorAll("button[title]")].find(b=>b.querySelector(".lucide-languages"));const mode=header.querySelector(".lucide-sun").closest("button").parentElement;const rect=e=>{const r=e.getBoundingClientRect();return {x:r.x,y:r.y,width:r.width,height:r.height,center:r.y+r.height/2};};return {overflow:header.scrollWidth>innerWidth,api:rect(api),mode:rect(mode),language:rect(language),animation:getComputedStyle(api,"::after").animationName};})()');
   const layout = await evaluate(`(() => {
    const header = document.querySelector('header');
    const brand = header.querySelector('h1').parentElement.parentElement;
    const rect = element => { const r = element.getBoundingClientRect(); return { x:r.x, y:r.y, width:r.width, height:r.height }; };
    const h = rect(header), b = rect(brand);
    const theme = rect(header.querySelector('.lucide-palette').parentElement.parentElement);
    const controls = [...header.querySelectorAll('button')];
    const obstructed = controls.filter(button => {
     const r = button.getBoundingClientRect();
     return document.elementFromPoint(r.x + r.width/2, r.y + r.height/2)?.closest('button') !== button;
    }).length;
    const regions = [rect(header.querySelector('[data-testid="api-key-manage"]')), theme,
     rect(header.querySelector('.lucide-sun').closest('button').parentElement),
     rect(header.querySelector('.lucide-languages').closest('button')), b, rect(header.lastElementChild)];
    const overlap = regions.some((a, i) => regions.slice(i+1).some(c =>
     Math.min(a.x+a.width,c.x+c.width)-Math.max(a.x,c.x)>1 && Math.min(a.y+a.height,c.y+c.height)-Math.max(a.y,c.y)>1));
    const wordmark = rect(brand.firstElementChild);
    return { centeringError: Math.max(Math.abs(b.x+b.width/2-h.x-h.width/2), Math.abs(wordmark.x+wordmark.width/2-h.x-h.width/2)), theme, obstructed, overlap };
   })()`);
   results.push({width,colorMode:mode,locale,found,validation,...metrics,...layout,sameControlsRow:Math.abs(metrics.mode.center-metrics.language.center)<1 && Math.abs(layout.theme.y+layout.theme.height/2-metrics.language.center)<1});
  }
 }
 await cdp('Emulation.setDeviceMetricsOverride',{width:1280,height:240,deviceScaleFactor:1,mobile:false});
 await evaluate('document.getElementById("fixture").innerHTML=window.variants["zh-CN/unconfigured/true"]');
 if (results.some(result => result.overflow)) throw new Error('Header overflow remains: ' + JSON.stringify(results.filter(result => result.overflow)));
 await writeFile(join(output, 'results.json'), JSON.stringify(results, null, 2));
 if (results.some(result => result.centeringError > 1)) throw new Error('Logo is off center: ' + JSON.stringify(results.filter(result => result.centeringError > 1).map(({width,locale,found,centeringError})=>({width,locale,found,centeringError}))));
 if (results.some(result => result.overlap || result.obstructed)) throw new Error('Header controls overlap or cannot be clicked');
 if (results.some(result => result.width >= 768 && !result.sameControlsRow)) throw new Error('Desktop control group wrapping remains');
 if (results.some(result => result.width >= 1200 && Math.abs(result.api.center-result.language.center)>1)) throw new Error('Desktop API key entry left the controls row');
 const stateAnimations = {};
 for (const validation of ['unchecked','valid','invalid','network_error','service_error','config_error','checking','storage','unknown']) {
   await evaluate('document.getElementById("fixture").innerHTML=window.variants[' + JSON.stringify('zh-CN/' + validation + '/true') + ']');
   stateAnimations[validation] = await evaluate('getComputedStyle(document.querySelector("[data-testid=api-key-manage]"),"::after").animationName');
 }
 if(Object.values(stateAnimations).some(name=>name!=='none')) throw new Error('Non-unconfigured state still animates');
 await evaluate('document.getElementById("fixture").innerHTML=window.variants["zh-CN/unconfigured/true"]');
 const normal = await evaluate('getComputedStyle(document.querySelector("[data-testid=api-key-manage]"),"::after").animationName');
 await cdp('Emulation.setEmulatedMedia',{features:[{name:'prefers-reduced-motion',value:'reduce'}]});
 const reduced = await evaluate('getComputedStyle(document.querySelector("[data-testid=api-key-manage]"),"::after").animationName');
 if(normal!=='api-key-breathe'||reduced!=='none') throw new Error('Reduced motion check failed');
 const screenshot = await cdp('Page.captureScreenshot',{format:'png'});
 await writeFile(join(output, 'header.png'),Buffer.from(screenshot.data,'base64'));
 await writeFile(join(output, 'results.json'),JSON.stringify({results,stateAnimations,normal,reduced},null,2));
 for (const [width, locale, found] of [[1200,'zh-CN',true],[1200,'en',false],[1344,'en',true],[1440,'zh-CN',false],[768,'en',false],[320,'en',false]]) {
  await cdp('Emulation.setDeviceMetricsOverride', { width, height:720, deviceScaleFactor:1, mobile:false });
  await evaluate('document.documentElement.dataset.mode="light"; document.getElementById("fixture").innerHTML=window.variants[' + JSON.stringify(locale + '/unconfigured/' + found) + ']');
  await delay(550); // Allow the existing light/dark background transition to finish.
  const height = await evaluate('Math.ceil(document.querySelector("header").getBoundingClientRect().height) + 12');
  const capture = await cdp('Page.captureScreenshot', { format:'png', clip:{ x:0, y:0, width, height, scale:1 } });
  await writeFile(join(output, width + '-' + locale + '-' + found + '.png'), Buffer.from(capture.data, 'base64'));
 }
 console.log(JSON.stringify({cases:results.length,maxCenteringError:Math.max(...results.map(result=>result.centeringError)),allWithoutOverflow:results.every(result=>!result.overflow),allControlsReachable:results.every(result=>!result.obstructed&&!result.overlap),desktopControlsSameRow:results.filter(result=>result.width>=768).every(result=>result.sameControlsRow),stateAnimations,normal,reduced},null,2));
} finally {
 socket?.close();
 if (!launchError && chrome.exitCode === null && chrome.signalCode === null) {
  const stopped = new Promise(resolve => chrome.once('exit', resolve));
  chrome.kill('SIGTERM');
  await stopped;
 }
 await rm(profile, { recursive: true, force: true });
 console.log('Layout evidence:', output);
}
