UPDATE instances SET jvm_args = replace(jvm_args, '\', '\\') WHERE instr(jvm_args, '\') > 0;
UPDATE instances SET minecraft_args = replace(minecraft_args, '\', '\\') WHERE instr(minecraft_args, '\') > 0;
