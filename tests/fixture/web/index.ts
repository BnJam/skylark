import { readFileSync } from 'fs';
import path from 'path';

interface Config {
    baseUrl: string;
    timeout: number;
}

/**
 * Load configuration from a JSON file.
 */
export function loadConfig(filePath: string): Config {
    const resolved = path.resolve(filePath);
    const raw = readFileSync(resolved, 'utf-8');
    return JSON.parse(raw) as Config;
}

/**
 * Build a URL from base and path segments.
 */
export function buildUrl(base: string, ...segments: string[]): string {
    const joined = segments
        .map(s => s.replace(/^\/+|\/+$/g, ''))
        .filter(s => s.length > 0)
        .join('/');
    return `${base.replace(/\/+$/, '')}/${joined}`;
}
