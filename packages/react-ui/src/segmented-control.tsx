import { useId, type ReactNode } from "react";
import { cn } from "cn";
import { RadioGroup, RadioGroupItem } from "./radio-group";

export interface SegmentedControlProps<Value extends string> {
  name: string;
  labelledBy: string;
  value: Value;
  options: readonly {
    value: Value;
    label: string;
    icon?: ReactNode;
    id?: string;
  }[];
  onValueChange: (value: Value) => void;
  disabled?: boolean;
  className?: string;
}

export function SegmentedControl<Value extends string>({
  name,
  labelledBy,
  options,
  value,
  onValueChange,
  disabled,
  className,
}: SegmentedControlProps<Value>) {
  const prefix = useId();
  return (
    <RadioGroup
      name={name}
      orientation="horizontal"
      aria-labelledby={labelledBy}
      disabled={disabled}
      className={cn("kit-segments", className)}
      value={value}
      onValueChange={(next) => onValueChange(next as Value)}
    >
      {options.map((option) => {
        const id = option.id ?? prefix + "-" + option.value;
        return (
          <label key={option.value} htmlFor={id}>
            <RadioGroupItem
              id={id}
              value={option.value}
              aria-label={option.label}
            />
            {option.icon}
            {option.label}
          </label>
        );
      })}
    </RadioGroup>
  );
}
