import { useState, useEffect } from 'react';
import { invoke } from '@tauri-apps/api/core';

const API_KEY = import.meta.env.VITE_API_KEY as string;
const VALIDATE_URL = import.meta.env.VITE_VALIDATE_URL as string;
const INTERVAL_MS = 86_400_000; // 24h

export function useApiKeyValidation(onLog?: (msg: string) => void): { apiKeyValid: boolean } {
  const [apiKeyValid, setApiKeyValid] = useState(false);

  useEffect(() => {
    const validate = async () => {
      try {
        onLog?.(`[API] Validating API key...`);
        const result = await invoke<{ valid: boolean; status: number; message: string }>(
          'validate_api_key',
          { apiKey: API_KEY, url: VALIDATE_URL }
        );
        onLog?.(`[API] Validation response: ${result.status} — ${result.message}`);
        setApiKeyValid(result.valid);
      } catch (e) {
        onLog?.(`[API] Validation failed: ${e}`);
        setApiKeyValid(false);
      }
    };

    validate();
    const id = setInterval(validate, INTERVAL_MS);
    return () => clearInterval(id);
  }, []);

  return { apiKeyValid };
}
