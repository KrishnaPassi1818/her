import { describe, it, expect } from 'vitest';
import { LruCache } from '../utils/lru-cache.js';

describe('LruCache', () => {
  it('evicts the least recently used entry when exceeding maxSize', () => {
    const cache = new LruCache<string, number>(2);
    cache.set('a', 1);
    cache.set('b', 2);
    expect(cache.get('a')).toBe(1); // 'a' is now MRU, 'b' is LRU
    cache.set('c', 3); // evicts 'b'
    expect(cache.has('b')).toBe(false);
    expect(cache.get('a')).toBe(1);
    expect(cache.get('c')).toBe(3);
    expect(cache.size).toBe(2);
  });

  it('rejects maxSize < 1', () => {
    expect(() => new LruCache(0)).toThrow();
  });
});
