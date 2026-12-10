import { useState } from "react";
import { Button, InlineDialog, Money, TopItemsCard } from "../../components/ui";
import { formatQty } from "../../lib/format/qty";
import { routes } from "../../lib/routes";

type GroupRow = {
  id: number | string | null;
  name: string;
  qty: number | null;
  unit: string | null;
  value: number;
  unknown?: number;
  variants?: { id: number; name: string; qty: number; unit: string; value: number | null }[];
};

const rowKey = ({ id, name, unit }: GroupRow) => JSON.stringify([id, id == null ? name : null, unit]);

export function GroupRollup({ title, subtitle, valueLabel, groups, loading, error, onRetry }: {
  title: string;
  subtitle?: string;
  valueLabel: string;
  groups: GroupRow[];
  loading: boolean;
  error?: unknown;
  onRetry: () => void;
}) {
  const [selected, setSelected] = useState<string | null>(null);
  const group = groups.find((g) => rowKey(g) === selected);
  return (
    <>
      <TopItemsCard title={title} subtitle={subtitle} ranked={false}
        columns={[{ label: "Group" }, { label: "Qty" }, { label: valueLabel, width: "w-24" }, { label: "Details", width: "w-20" }]}
        loading={loading} error={error} onRetry={onRetry}
        items={groups.map((g) => ({
          id: rowKey(g),
          name: g.name,
          cells: [
            g.qty == null || !g.unit ? "—" : formatQty(g.qty, g.unit),
            g.unknown && g.variants?.length === g.unknown ? "Unknown price" : (
              <>
                <Money paise={g.value} />
                {!!g.unknown && <div>{g.unknown} unpriced</div>}
              </>
            ),
            g.variants?.length
              ? <Button size="xs" variant="ghost" aria-label={`View variations for ${g.name}${g.unit ? ` (${g.unit})` : ""}`}
                  onClick={() => setSelected(rowKey(g))}>Variations</Button>
              : null,
          ],
        }))}
      />
      {group && (
        <InlineDialog open size="lg" title={group.name} description={group.unknown ? `${group.unknown} without a retail price. Their value is excluded from the group total.` : "Variation breakdown."}
          onClose={() => setSelected(null)}>
          <TopItemsCard title="Variations" ranked={false}
            columns={[{ label: "Variation" }, { label: "Qty" }, { label: valueLabel, width: "w-24" }]}
            items={group.variants?.map((v) => ({
              id: v.id, name: v.name, href: routes.item(v.id),
              cells: [formatQty(v.qty, v.unit), v.value == null ? "Unknown price" : <Money paise={v.value} />],
            }))}
          />
        </InlineDialog>
      )}
    </>
  );
}
