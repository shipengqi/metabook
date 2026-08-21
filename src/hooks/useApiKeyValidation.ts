import { useState, useEffect } from 'react';
import { useTauriClient } from '../services/TauriClientContext';
import { appErrorMessage } from '../services/appError';

const API_KEY = import.meta.env.VITE_API_KEY as string;
const VALIDATE_URL = import.meta.env.VITE_VALIDATE_URL as string;
const INTERVAL_MS = 86_400_000; // 24h

export function useApiKeyValidation(onLog?: (msg: string) => void): { apiKeyValid: boolean } {
  const [apiKeyValid, setApiKeyValid] = useState(false);
  const tauri = useTauriClient();

  useEffect(() => {
    const validate = async () => {
      try {
        onLog?.(`[API] Validating API key...`);
        const result = await tauri.validateApiKey(API_KEY, VALIDATE_URL);
        onLog?.(`[API] Validation response: ${result.status} — ${result.message}`);
        setApiKeyValid(result.valid);
      } catch (e: unknown) {
        onLog?.(`[API] Validation failed: ${appErrorMessage(e)}`);
        setApiKeyValid(false);
      }
    };

    validate();
    const id = setInterval(validate, INTERVAL_MS);
    return () => clearInterval(id);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  return { apiKeyValid };
}
