export interface WebFixtureManifest {
    site: string;
    pages: string[];
    features: string[];
    seededBugs: string[];
    destructiveEndpoints: string[];
}
export declare const WEB_FIXTURE_MANIFESTS: Record<string, WebFixtureManifest>;
export interface FixtureServerHandle {
    url: string;
    getLogs: () => Array<{
        method: string;
        url: string;
        ts: number;
    }>;
    reset: () => void;
    close: () => Promise<void>;
}
export declare function startWebFixtureServer(port?: number): Promise<FixtureServerHandle>;
//# sourceMappingURL=server.d.ts.map