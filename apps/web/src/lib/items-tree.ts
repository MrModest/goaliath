import type { BacklogItem } from "./api-types"

export type ItemNode = {
  item: BacklogItem
  matches: boolean
  children: ItemNode[]
}

export function buildItemsTree(items: BacklogItem[], matches: BacklogItem[]): ItemNode[] {
  const itemsByKey = new Map(items.map((item) => [item.key, item]))
  const matchingKeys = new Set(matches.map((item) => item.key))
  const nodes = new Map<string, ItemNode>()
  const roots: ItemNode[] = []

  for (const match of matches) {
    const ancestors = match.breadcrumb.flatMap((crumb) => {
      const item = crumb.kind === "task" ? itemsByKey.get(crumb.key) : undefined
      return item ? [item] : []
    })
    let siblings = roots
    for (const item of [...ancestors, match]) {
      let node = nodes.get(item.key)
      if (!node) {
        node = { item, matches: matchingKeys.has(item.key), children: [] }
        nodes.set(item.key, node)
        siblings.push(node)
      }
      siblings = node.children
    }
  }

  return roots
}
