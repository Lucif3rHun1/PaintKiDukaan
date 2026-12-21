export type PriceBasis = "per_unit" | "sqft" | "metre" | "kg";

export type DimensionsDraft = { length: string; width: string; unit_id: string };

export type RateTarget =
  | { type: "group" }
  | { type: "axis"; axisId: number; valueId: number }
  | { type: "variation"; variationId: number };

export type RateEdit = { base: string; text: string };

export type FieldEdits<T> = { [K in keyof T]?: { base: T[K]; value: T[K] } };

export type GroupFields = {
  name: string;
  brand: string;
  category: string;
  units: { basis: PriceBasis; sellId: string };
  whole: boolean;
};

export type VariationFields = {
  selected: Record<number, number>;
  label: string;
  minimum: string;
  dims: DimensionsDraft;
  location: { primary: number | null; sub: number | null };
  position: string;
  label1: string;
  label2: string;
};

export type GroupedInventoryDraft =
  | {
    kind: "group"; groupId: number | null; templateId: string; edits: FieldEdits<GroupFields>;
    axes: { key: number; name: string }[]; nextAxisKey: number; dims: DimensionsDraft;
  }
  | { kind: "axis"; axisId: number | null; edits: FieldEdits<{ name: string }> }
  | { kind: "axis-value"; axisId: number; valueId: number | null; edits: FieldEdits<{ text: string }> }
  | { kind: "rates"; target: RateTarget; retail?: RateEdit; cost?: RateEdit }
  | {
    kind: "variation"; variationId: number | null; edits: FieldEdits<VariationFields>; dimEdited: boolean;
  }
  | {
    kind: "bulk"; selected: number[]; preview: boolean;
    dimensionValues: Record<number, DimensionsDraft>; dimensionAxis: number | undefined;
  }
  | { kind: "archive"; variationId: number | null };

export type GroupedForm = {
  checkpointKey: string;
  onDirty: () => void;
  onClose: () => void;
  onSaved: () => void;
};
