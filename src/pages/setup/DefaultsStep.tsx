import { useTranslation } from "react-i18next";
import { SearchSelect } from "../../components/ui/SearchSelect";
import { FormField } from "../account/FormField";
import { SwitchRow } from "../../components/ui/SwitchRow";
import { timezoneOptions } from "../settings/timezones";

export interface DefaultsDraft {
  timezone: string;
  publicUrl: string;
  upnp: boolean;
  stopTimeout: string;
}

interface DefaultsStepProps {
  value: DefaultsDraft;
  onChange: (value: DefaultsDraft) => void;
  /** A hosted panel's address and port forwarding belong to the hosting provider. */
  showPublicUrl: boolean;
  showUpnp: boolean;
}

const TIMEZONES = timezoneOptions();

export function DefaultsStep({ value, onChange, showPublicUrl, showUpnp }: DefaultsStepProps) {
  const { t } = useTranslation();
  return (
    <div className="space-y-5">
      <SearchSelect
        label={t("setup.timezone")}
        options={TIMEZONES}
        value={value.timezone}
        onChange={(timezone) => timezone && onChange({ ...value, timezone })}
      />
      {showPublicUrl && (
        <FormField
          label={t("setup.publicUrl")}
          type="url"
          inputMode="url"
          value={value.publicUrl}
          onChange={(publicUrl) => onChange({ ...value, publicUrl })}
          description={t("setup.publicUrlHint")}
        />
      )}
      <FormField
        label={t("setup.stopTimeout")}
        inputMode="numeric"
        value={value.stopTimeout}
        onChange={(stopTimeout) => onChange({ ...value, stopTimeout })}
        description={t("setup.stopTimeoutHint")}
      />
      {showUpnp && (
        <SwitchRow
          label={t("setup.upnp")}
          description={t("setup.upnpHint")}
          isSelected={value.upnp}
          onChange={(upnp) => onChange({ ...value, upnp })}
        />
      )}
    </div>
  );
}
