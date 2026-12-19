import { Label } from "@heroui/react";
import type { ChainCondition, ScheduleRecord, Trigger } from "../../api/schedules";
import { OptionSelect } from "../runtime/OptionSelect";
import { DateTimeInput, NumberInput, TimeInput } from "./FormFields";
import { CONDITION_OPTIONS, TRIGGER_OPTIONS, UNIT_OPTIONS, defaultTrigger, type TriggerKind } from "./model";
import { WeekdayPicker } from "./WeekdayPicker";

interface TriggerEditorProps {
  value: Trigger;
  others: ScheduleRecord[];
  onChange: (trigger: Trigger) => void;
}

export function TriggerEditor({ value, others, onChange }: TriggerEditorProps) {
  const options = TRIGGER_OPTIONS.filter((option) => option.id !== "after_schedule" || others.length > 0 || value.kind === option.id);
  const select = (kind: TriggerKind) => {
    const next = defaultTrigger(kind);
    onChange(next.kind === "after_schedule" ? { ...next, schedule_id: others[0]?.id ?? 0 } : next);
  };

  return (
    <div className="space-y-4">
      <OptionSelect
        label="When"
        options={options}
        value={value.kind}
        onChange={(kind) => kind && select(kind as TriggerKind)}
      />
      <TriggerFields value={value} others={others} onChange={onChange} />
    </div>
  );
}

function TriggerFields({ value, others, onChange }: TriggerEditorProps) {
  switch (value.kind) {
    case "interval":
      return (
        <div className="flex flex-wrap items-end gap-3">
          <NumberInput label="Every" min={1} value={value.every} onChange={(every) => onChange({ ...value, every })} />
          <OptionSelect
            label="Unit"
            options={UNIT_OPTIONS}
            value={value.unit}
            onChange={(unit) => unit && onChange({ ...value, unit: unit as "minutes" | "hours" })}
            className="min-w-36"
          />
        </div>
      );
    case "daily":
      return <TimeInput label="Time" value={value.time} onChange={(time) => onChange({ ...value, time })} />;
    case "weekly":
      return (
        <div className="space-y-4">
          <div className="space-y-1.5">
            <Label className="text-sm font-medium text-ink-2">Days</Label>
            <WeekdayPicker value={value.days} onChange={(days) => onChange({ ...value, days })} />
          </div>
          <TimeInput label="Time" value={value.time} onChange={(time) => onChange({ ...value, time })} />
        </div>
      );
    case "monthly":
      return (
        <div className="flex flex-wrap items-end gap-3">
          <NumberInput label="Day of month" min={1} value={value.day} max={31} onChange={(day) => onChange({ ...value, day })} />
          <TimeInput label="Time" value={value.time} onChange={(time) => onChange({ ...value, time })} />
        </div>
      );
    case "once":
      return <DateTimeInput label="Date and time" value={value.at} onChange={(at) => onChange({ ...value, at })} />;
    case "empty_for":
      return (
        <NumberInput label="Minutes empty" min={1} value={value.minutes} onChange={(minutes) => onChange({ ...value, minutes })} />
      );
    case "after_schedule":
      return (
        <div className="flex flex-wrap items-end gap-3">
          <OptionSelect
            label="Schedule"
            options={others.map((other) => ({ id: String(other.id), label: other.schedule.name }))}
            value={value.schedule_id ? String(value.schedule_id) : null}
            onChange={(id) => id && onChange({ ...value, schedule_id: Number(id) })}
            placeholder="Choose a schedule"
            className="min-w-52 flex-1"
          />
          <OptionSelect
            label="Runs when it"
            options={CONDITION_OPTIONS}
            value={value.condition}
            onChange={(condition) => condition && onChange({ ...value, condition: condition as ChainCondition })}
            className="min-w-36"
          />
        </div>
      );
    default:
      return null;
  }
}
