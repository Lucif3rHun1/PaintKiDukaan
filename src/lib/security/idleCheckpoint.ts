import type { InwardDimensions, InwardEntryMode, PaymentMode, PaymentSplit, ReceiptKind, ReceiveInward, VendorInwardPreference } from "../../pos/types";
import type { SectionPrintConfig } from "../../barcodes/printConfigTypes";
import type { GroupedInventoryDraft } from "../../domain/items/groupedDraft";
import type { Session } from "./session";
import type { WriteIntent } from "../types";

type SaleLine = {
  kind: "item" | "formula";
  item_id: number | null;
  formula_id: number | null;
  item_name?: string;
  display_name?: string | null;
  qty: number;
  price: number;
  unit_type: string;
  line_discount: number;
  shade_note?: string | null;
};

type InwardLine = {
  row_id: string;
  item_id: number;
  item_name: string;
  sku_code: string;
  qty: number;
  unit_type: string;
  unit_code: string;
  cost_price: number;
  retail_price: number;
  last_retail: number | null;
  purchase_unit_id: number | null;
  qty_per_purchase_unit: number;
};

export type InwardPhysicalLine = {
  rowId: string;
  itemId: number;
  groupId: number | null;
  name: string;
  qty: number;
  mode: InwardEntryMode;
  dimensions?: InwardDimensions;
  legacyUnit?: string;
  legacyPackageFactor?: number;
};

export type InwardPhysicalCheckpoint = {
  lines: InwardPhysicalLine[];
  entry: InwardPhysicalLine | null;
  editingRow: string | null;
  kind: ReceiptKind;
  preference: VendorInwardPreference | null;
};

export type InwardVariationCheckpoint = {
  groupId: number;
  label: string;
  axes: [axisId: number, valueId: number][];
  length: string;
  width: string;
  unitId: number;
  interrupted: boolean;
};

export type SaleMoneyField = "discount" | `line:${number}:${"rate" | "discount" | "amount"}` | `tender:${PaymentMode}`;
export type ReturnMoneyField = `rate:${number}` | `tender:${PaymentMode}`;
type InwardMoneyField = "cost" | "retail";
export type CloseMoneyField = "opening" | "cashIn" | "cashOut" | "counted";
export type ItemMoneyField = "retail" | "cost" | "promo";
export type RawMoney<K extends string> = Partial<Record<K, string>>;

export type IdleEditorKind = "item" | "formula" | "customer" | "vendor" | "payment" | "groupedInventory";
export type IdleEditorDialog<K extends IdleEditorKind = IdleEditorKind> = {
  [P in K]: { kind: P; fields: CheckpointFields<P> }
}[K];
export type SaleEditorDialog = IdleEditorDialog<"item" | "formula" | "customer">;
export type InwardEditorDialog = IdleEditorDialog<"item" | "vendor">;

type CheckpointData = {
  groupedInventory: GroupedInventoryDraft;
  sale: {
    intent?: WriteIntent;
    kind: "quotation" | "final" | "fbill";
    customerId: number | null;
    lines: SaleLine[];
    billDiscount: number;
    splits: PaymentSplit[];
    validityDays: number;
    walkIn: boolean;
    ackFlag: boolean;
    lastUsedUnit: string;
    raw: RawMoney<SaleMoneyField>;
    dialog?: SaleEditorDialog | null;
  };
  inward: {
    lines: InwardLine[];
    entry: InwardLine;
    editingIndex: number | null;
    vendorId: number | null | undefined;
    locationId: number | null;
    headerEdited: boolean;
    billNumber: string;
    billDate: string;
    notes: string;
    raw: RawMoney<InwardMoneyField>;
    dialog?: InwardEditorDialog | null;
    physical?: InwardPhysicalCheckpoint;
    quickVariation?: InwardVariationCheckpoint | null;
    receiptAttempt?: { draftId: number; request: ReceiveInward; queueLabels: boolean; rejected?: true };
  };
  return: {
    intent?: WriteIntent;
    saleId: number | null;
    lines: { sale_item_id: number; qty: number; price?: number }[];
    editedSplits: PaymentSplit[] | null;
    reason: string;
    raw: RawMoney<ReturnMoneyField>;
  };
  dayClose: {
    intent?: WriteIntent;
    date: string;
    opening: number | null;
    cashIn: number;
    cashOut: number;
    counted: number;
    notes: string;
    denom: Record<number, number>;
    useDenom: boolean;
    raw: RawMoney<CloseMoneyField>;
  };
  item: {
    name: string;
    brandId: number | null;
    category: string;
    sellUnitId: number | null;
    sellUnitCode: string;
    unitsPerPack: string;
    prices?: { retail: number; cost: number; promo: number | null; raw: RawMoney<ItemMoneyField> };
    primaryLocationId: number;
    subLocationId: number | null;
    position: string;
    labelLine1: string;
    labelLine2: string;
    minStock: string;
    openingStock: string;
  };
  formula: {
    idCode: string;
    name: string;
    withBase: boolean;
    baseItemId: number | null;
    price: number;
    raw: RawMoney<"price">;
  };
  customer: {
    name: string;
    phone: string;
    typeId: string;
    notes: string;
    ownerFields?: { flagged: boolean; opening: number; raw: RawMoney<"opening"> };
  };
  shop: {
    name: string;
    phone: string;
    gstin: string;
    address: string;
  };
  vendor: {
    name: string;
    phone: string;
    notes: string;
    ownerFields?: { opening: number; raw: RawMoney<"opening"> };
  };
  payment: PaymentTarget & {
    amount: number;
    raw: RawMoney<"amount">;
    mode: "cash" | "upi" | "card" | "bank" | "cheque";
    reference: string;
    date: string;
    notes: string;
  };
  labels: {
    activeTab: "items" | "custom";
    selectedItemId: number | null;
    count: number;
    line1: string;
    line2: string;
    skuOverride: string;
    customMode: "freetext" | "sequence";
    customText: string;
    customCount: number;
    seqType: "numeric" | "lowercase" | "uppercase";
    seqPrefix: string;
    seqSuffix: string;
    seqStart: number;
    seqCount: number;
    groups: {
      id: number;
      itemId?: number;
      itemName: string;
      copies: number;
      labels: { barcode?: string; sku?: string; line1?: string; line2?: string; line3?: string }[];
    }[];
    printed: boolean;
    layouts: Partial<Record<"items" | "custom", SectionPrintConfig>>;
    operation: LabelOperation | null;
  };
};

export type LabelOperation = "print" | "download" | "history";
export type PaymentTarget = {
  partyKind: "customer" | "vendor";
  partyId: number;
  saleId: number | null;
};

export function paymentCheckpointKey(host: string, { partyKind, partyId, saleId }: PaymentTarget): string {
  return `${host}|${partyKind}:${partyId}|${saleId ?? ""}`;
}

export type CheckpointKind = keyof CheckpointData;
export type CheckpointFields<K extends CheckpointKind> = CheckpointData[K] & { interruptedWrite: boolean };
type Entry<K extends CheckpointKind> = { kind: K; key: string; fields: CheckpointFields<K> };
type AnyEntry = { [K in CheckpointKind]: Entry<K> }[CheckpointKind];

let captureForm: (() => AnyEntry | null) | undefined;
let pending: {
  source: string;
  userId: number;
  role: NonNullable<Session["user"]>["role"];
  pinRole: Session["pinRole"];
  entry: AnyEntry | null;
} | undefined;
let ready: AnyEntry | null = null;

export function registerCheckpoint<K extends CheckpointKind>(
  kind: K, key: string, capture: () => CheckpointFields<K> | null,
) {
  const registered = () => {
    const fields = capture();
    return fields ? { kind, key, fields } as AnyEntry : null;
  };
  captureForm = registered;
  return () => { if (captureForm === registered) captureForm = undefined; };
}

export function captureIdleCheckpoint(session: Session) {
  clearIdleCheckpoint();
  if (!session.generation || !session.pinRole || session.locked || !session.user) return;
  pending = {
    source: session.generation,
    userId: session.user.id,
    role: session.user.role,
    pinRole: session.pinRole,
    entry: captureForm?.() ?? null,
  };
}

export function isStaffResumeAvailable(): boolean {
  return pending !== undefined && pending.role !== "owner";
}

export function clearIdleCheckpoint() {
  pending = undefined;
  ready = null;
}

export function releaseIdleCheckpoint(proof: string | undefined, session: Session) {
  ready = pending && pending.source === proof && pending.userId === session.user?.id
    && pending.role === session.user.role && pending.pinRole === session.pinRole ? pending.entry : null;
  pending = undefined;
}

export function readIdleCheckpoint<K extends CheckpointKind>(kind: K, key: string): Entry<K> | null {
  return ready?.kind === kind && ready.key === key ? ready as Entry<K> : null;
}

export function readIdlePaymentTarget(host: string): PaymentTarget | null {
  if (ready?.kind !== "payment") return null;
  const { partyKind, partyId, saleId } = ready.fields;
  const target = { partyKind, partyId, saleId };
  return ready.key === paymentCheckpointKey(host, target) ? target : null;
}

export function acknowledgeIdleCheckpoint<K extends CheckpointKind>(entry: Entry<K> | null) {
  if (ready === entry) ready = null;
}
