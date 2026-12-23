// Turns a cell's arrays into three.js objects: an instanced mesh and an explicit mesh per render layer, placed at the cell's corner.

import { BufferAttribute, BufferGeometry, Group, Mesh, type ShaderMaterial, type Texture, Vector2 } from "three";
import { CELL_BLOCKS } from "./bundle";
import { createExplicitMaterial, createInstanceGeometry, createInstanceMaterial } from "./cell-shader";
import type { LayerArrays } from "./instances";
import { createLightUniforms, type LightUniforms } from "./light-shader";

export interface CellMaterials {
  /** Per layer: opaque, cutout, translucent. */
  instanced: ShaderMaterial[];
  explicit: ShaderMaterial[];
  /** The lighting every material reads. */
  light: LightUniforms;
}

export function createCellMaterials(atlas: Texture, atlasWidth: number, atlasHeight: number): CellMaterials {
  const atlasSize = new Vector2(atlasWidth, atlasHeight);
  const light = createLightUniforms();
  return {
    instanced: [
      createInstanceMaterial({ atlas, atlasSize, light, cutout: false, translucent: false }),
      createInstanceMaterial({ atlas, atlasSize, light, cutout: true, translucent: false }),
      createInstanceMaterial({ atlas, atlasSize, light, cutout: false, translucent: true }),
    ],
    explicit: [
      createExplicitMaterial({ atlas, light, cutout: false, translucent: false }),
      createExplicitMaterial({ atlas, light, cutout: true, translucent: false }),
      createExplicitMaterial({ atlas, light, cutout: false, translucent: true }),
    ],
    light,
  };
}

export interface CellObject {
  group: Group;
  /** The arrays the cell is drawn from, kept so a click can be matched against them. */
  layers: LayerArrays[];
  dispose(): void;
}

export function buildCell(cell: [number, number, number], layers: LayerArrays[], materials: CellMaterials): CellObject {
  const group = new Group();
  group.position.set(cell[0] * CELL_BLOCKS, cell[1] * CELL_BLOCKS, cell[2] * CELL_BLOCKS);
  const geometries: BufferGeometry[] = [];
  layers.forEach((layer, index) => {
    if (layer.instances.count > 0) {
      const geometry = createInstanceGeometry(layer.instances);
      geometries.push(geometry);
      group.add(new Mesh(geometry, materials.instanced[index]));
    }
    if (layer.explicit.quads > 0) {
      const geometry = new BufferGeometry();
      geometry.setAttribute("position", new BufferAttribute(layer.explicit.positions, 3));
      geometry.setAttribute("uv", new BufferAttribute(layer.explicit.uvs, 2));
      geometry.setAttribute("color", new BufferAttribute(layer.explicit.colours, 3));
      geometry.setAttribute("aLevels", new BufferAttribute(layer.explicit.levels, 2));
      geometry.setIndex(new BufferAttribute(layer.explicit.indices, 1));
      geometry.computeBoundingSphere();
      geometries.push(geometry);
      group.add(new Mesh(geometry, materials.explicit[index]));
    }
  });
  return {
    group,
    layers,
    dispose: () => geometries.forEach((geometry) => geometry.dispose()),
  };
}
