export interface ScriptRun {
  id: string;
  scriptName: string;
  devices: string[];
  status: 'running' | 'stopping' | 'stopped' | 'error';
  logs: ScriptLogLine[];
}

export interface ScriptLogLine {
  id: string;
  line: string;
  stream: 'stdout' | 'stderr';
  timestamp: number;
}
