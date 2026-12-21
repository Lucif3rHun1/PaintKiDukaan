import type { PinRole, Role } from "../types";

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
