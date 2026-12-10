import { create, type StoreApi, type UseBoundStore } from "zustand";
import { toast } from "../feedback/toast";
import type { AuthSessionResponse, PinRole } from "../types";
import { captureIdleCheckpoint, clearIdleCheckpoint, releaseIdleCheckpoint } from "./idleCheckpoint";

const SESSION_GENERATION = /^[1-9][0-9]*$/;
const MAX_SESSION_GENERATION = "18446744073709551615";

function generationAfter(candidate: string, previous: string): boolean {
  return candidate.length === previous.length ? candidate > previous : candidate.length > previous.length;
}

export function isSessionGeneration(generation: unknown): generation is string {
  return typeof generation === "string" && !generationAfter(generation, MAX_SESSION_GENERATION)
    && SESSION_GENERATION.test(generation);
}

export type Role = "owner" | "cashier" | "stocker";

export interface User {
  id: number;
  name: string;
  role: Role;
}

export interface Session {
  user: User | null;
  locked: boolean;
  pinRole: PinRole | null;
  generation?: string;
}

export function sessionFromAuth({ user, locked, pin_role, generation }: AuthSessionResponse): Session {
  const pinRole = pin_role === "real" || pin_role === "decoy" || pin_role === "duress" ? pin_role : null;
  return {
    user, locked, pinRole,
    generation: pinRole && isSessionGeneration(generation) ? generation : undefined,
  };
}

export function isLockedIdentityResponse(response: AuthSessionResponse): boolean {
  return response?.locked === true && response.user === null && response.pin_role === null
    && (response.generation === "0" || isSessionGeneration(response.generation));
}

export type { Bootstrap } from "../types";

export type AppPhase =
  | "loading"
  | "first-launch"
  | "locking"
  | "lock-failed"
  | "locked"
  | "unlocked"
  | "restore-recovery"
  | "keystore-error";

interface SecurityState {
  phase: AppPhase;
  session: Session;
  loginUsers: User[];
  setPhase(p: AppPhase): void;
  setSession(s: Session): void;
  setLoginUsers(users: User[]): void;
  setLocked(capture?: boolean): void;
  acceptSession(session: Session, proof?: string): boolean;
  acceptUnlock(response: AuthSessionResponse, proof?: string): boolean;
  reset(): void;
  isUnlocked(): boolean;
  isOwner(): boolean;
  isDecoy(): boolean;
  isDuress(): boolean;
}

export const LOCKED_SESSION: Session = { user: null, locked: true, pinRole: null };

let uiEpoch = 0;
let tornDownThrough: string | undefined;
let usbAccessSuspended = false;

export function setUsbAccessSuspended(suspended: boolean): void {
  usbAccessSuspended = suspended;
}

export function isUsbAccessSuspended(): boolean {
  return usbAccessSuspended;
}

// The backend increments generations on each session transition. Keep only the
// highest confirmed teardown, including notices received before their auth reply.
export function recordSessionTeardown(generation: unknown): generation is string {
  if (!isSessionGeneration(generation)) return false;
  if (tornDownThrough === undefined || generationAfter(generation, tornDownThrough)) {
    tornDownThrough = generation;
  }
  return true;
}

export function takeUiLease(): () => boolean {
  const epoch = uiEpoch;
  const { session, phase } = useSecurity.getState();
  return () => {
    const current = useSecurity.getState();
    return uiEpoch === epoch && current.session === session && current.phase === phase
      && (phase !== "unlocked" || !usbAccessSuspended);
  };
}

export const useSecurity: UseBoundStore<StoreApi<SecurityState>> = create<SecurityState>(
  (set, get) => ({
    phase: "loading",
    session: LOCKED_SESSION,
    loginUsers: [],
    setPhase: (phase) => {
      const previous = get().phase;
      if (previous !== phase) uiEpoch++;
      if (phase !== "locking" && phase !== "lock-failed" && phase !== "locked") clearIdleCheckpoint();
      if ((get().phase === "unlocked") !== (phase === "unlocked")) toast.clear();
      set({ phase });
    },
    setSession: (session) => {
      uiEpoch++;
      clearIdleCheckpoint();
      set({ session });
    },
    setLoginUsers: (loginUsers) => set({ loginUsers }),
    setLocked: (capture) => {
      if (capture) captureIdleCheckpoint(get().session);
      uiEpoch++;
      toast.clear();
      set({ phase: "locked", session: LOCKED_SESSION, loginUsers: [] });
    },
    acceptSession: (session, proof) => {
      if (!session.user || session.locked) return false;
      const current = get();
      if (current.phase === "unlocked" && current.session.generation
          && (!session.generation || !generationAfter(session.generation, current.session.generation))) return false;
      if (tornDownThrough !== undefined
          && (!session.generation || !generationAfter(session.generation, tornDownThrough))) {
        clearIdleCheckpoint();
        current.setLocked();
        return false;
      }
      releaseIdleCheckpoint(proof, session);
      uiEpoch++;
      toast.clear();
      set({ session, phase: "unlocked", loginUsers: [] });
      return true;
    },
    acceptUnlock: (response, proof) => {
      const session = sessionFromAuth(response);
      if (!session.user || session.locked || !session.pinRole || !session.generation) {
        clearIdleCheckpoint();
        throw new Error("Could not verify the unlocked session. Quit and reopen the app.");
      }
      return get().acceptSession(session, proof);
    },
    reset: () => {
      uiEpoch++;
      tornDownThrough = undefined;
      clearIdleCheckpoint();
      set({ phase: "loading", session: LOCKED_SESSION, loginUsers: [] });
    },
    isUnlocked: () => get().phase === "unlocked" && get().session.user !== null,
    isOwner: () => get().session.user?.role === "owner",
    isDecoy: () => get().session.pinRole === "decoy",
    isDuress: () => get().session.pinRole === "duress",
  }),
);
