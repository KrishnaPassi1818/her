export interface DesktopEnvStatus {
    ready: boolean;
    available: Record<string, boolean>;
    missing: string[];
}
export declare function checkDesktopEvalEnv(): DesktopEnvStatus;
//# sourceMappingURL=doctor.d.ts.map