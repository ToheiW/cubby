import fuzzysort from 'fuzzysort';
import { utf16IndicesToCharIndices } from './highlight';
import {
  COMMAND_CATEGORY_LABELS,
  COMMAND_CATEGORY_ORDER,
  getVisibleCommands,
  type CommandCategory,
  type CommandContext,
  type CommandDefinition,
} from './registry';

export interface MatchedCommand {
  command: CommandDefinition;
  categoryLabel: string;
  score: number;
  titleMatchIndices: number[];
  matchedAlias: string | null;
  contextBoosted: boolean;
}

export interface CommandGroup {
  category: CommandCategory;
  label: string;
  items: MatchedCommand[];
}

const MIN_TOKEN_SCORE = 0.05;

function scoreSingleToken(
  token: string,
  command: CommandDefinition,
  categoryLabel: string
): {
  score: number;
  titleUtf16Indices: readonly number[];
  matchedAlias: string | null;
} | null {
  const titleMatch = fuzzysort.single(token, command.title);
  const categoryMatch = fuzzysort.single(token, categoryLabel);

  let bestAliasScore = 0;
  let bestAlias: string | null = null;
  for (const alias of command.aliases) {
    const aliasMatch = fuzzysort.single(token, alias);
    if (aliasMatch && aliasMatch.score > bestAliasScore) {
      bestAliasScore = aliasMatch.score;
      bestAlias = alias;
    }
  }

  const titleScore = titleMatch ? titleMatch.score : 0;
  const categoryScore = categoryMatch ? categoryMatch.score * 0.72 : 0;
  const aliasScore = bestAliasScore * 0.85;

  const bestScore = Math.max(titleScore, aliasScore, categoryScore);
  if (bestScore < MIN_TOKEN_SCORE) {
    return null;
  }

  // Exact or prefix title boost
  const loweredTitle = command.title.toLowerCase();
  const loweredToken = token.toLowerCase();
  let bonus = 0;
  if (loweredTitle === loweredToken) {
    bonus = 0.35;
  } else if (loweredTitle.startsWith(loweredToken)) {
    bonus = 0.2;
  } else if (loweredTitle.includes(loweredToken)) {
    bonus = 0.1;
  }

  const usedAlias = titleScore < MIN_TOKEN_SCORE && aliasScore >= categoryScore ? bestAlias : null;

  return {
    score: bestScore + bonus,
    titleUtf16Indices: titleMatch && titleMatch.score >= MIN_TOKEN_SCORE ? titleMatch.indexes : [],
    matchedAlias: usedAlias,
  };
}

/**
 * Matches and ranks visible commands for Command Mode (`>`).
 * - Empty query: returns all visible commands in canonical category order
 *   (Context-aware commands first).
 * - Non-empty query: runs multi-token `fuzzysort` matching over title, category,
 *   and curated aliases, returning Unicode-safe character indices for highlighting.
 */
export function matchCommands(
  query: string,
  ctx: CommandContext,
  registry?: readonly CommandDefinition[]
): MatchedCommand[] {
  const visible = getVisibleCommands(ctx, registry);
  const trimmed = query.trim();

  if (trimmed.length === 0) {
    const byOrder = [...visible].sort((a, b) => {
      const aBoost = a.isContextBoosted?.(ctx) ? 0 : 1;
      const bBoost = b.isContextBoosted?.(ctx) ? 0 : 1;
      if (aBoost !== bBoost) {
        return aBoost - bBoost;
      }
      return (
        COMMAND_CATEGORY_ORDER.indexOf(a.category) -
        COMMAND_CATEGORY_ORDER.indexOf(b.category)
      );
    });

    return byOrder.map((command) => ({
      command,
      categoryLabel: COMMAND_CATEGORY_LABELS[command.category],
      score: 1,
      titleMatchIndices: [],
      matchedAlias: null,
      contextBoosted: Boolean(command.isContextBoosted?.(ctx)),
    }));
  }

  const tokens = trimmed.split(/\s+/).filter((t) => t.length > 0);
  const matched: MatchedCommand[] = [];

  for (const command of visible) {
    const categoryLabel = COMMAND_CATEGORY_LABELS[command.category];
    const contextBoosted = Boolean(command.isContextBoosted?.(ctx));

    // Try whole-query match on title first so VS Code acronym typing (e.g. "ptd", "ewb")
    // gets a crisp full-sequence score and clean highlight spans.
    const wholeTitleMatch = fuzzysort.single(trimmed, command.title);

    let totalScore = 0;
    let allTokensMatched = true;
    const mergedTitleUtf16 = new Set<number>();
    let firstMatchedAlias: string | null = null;

    for (const token of tokens) {
      const tokenRes = scoreSingleToken(token, command, categoryLabel);
      if (!tokenRes) {
        allTokensMatched = false;
        break;
      }
      totalScore += tokenRes.score;
      for (const idx of tokenRes.titleUtf16Indices) {
        mergedTitleUtf16.add(idx);
      }
      if (!firstMatchedAlias && tokenRes.matchedAlias) {
        firstMatchedAlias = tokenRes.matchedAlias;
      }
    }

    if (!allTokensMatched) {
      // Fallback: if the user typed a single spaceless acronym across words that matched whole title
      if (wholeTitleMatch && wholeTitleMatch.score >= MIN_TOKEN_SCORE) {
        totalScore = wholeTitleMatch.score;
        for (const idx of wholeTitleMatch.indexes) {
          mergedTitleUtf16.add(idx);
        }
      } else {
        continue;
      }
    } else if (wholeTitleMatch && wholeTitleMatch.score >= MIN_TOKEN_SCORE) {
      totalScore = Math.max(totalScore / tokens.length, wholeTitleMatch.score + 0.15);
      mergedTitleUtf16.clear();
      for (const idx of wholeTitleMatch.indexes) {
        mergedTitleUtf16.add(idx);
      }
    } else {
      totalScore = totalScore / tokens.length;
    }

    if (contextBoosted) {
      totalScore += 0.18;
    }

    const titleMatchIndices = utf16IndicesToCharIndices(
      command.title,
      Array.from(mergedTitleUtf16)
    );

    matched.push({
      command,
      categoryLabel,
      score: totalScore,
      titleMatchIndices,
      matchedAlias: titleMatchIndices.length === 0 ? firstMatchedAlias : null,
      contextBoosted,
    });
  }

  matched.sort((a, b) => {
    if (b.score !== a.score) {
      return b.score - a.score;
    }
    if (a.contextBoosted !== b.contextBoosted) {
      return a.contextBoosted ? -1 : 1;
    }
    return a.command.title.localeCompare(b.command.title);
  });

  return matched;
}

export function groupMatchedCommands(
  items: readonly MatchedCommand[],
  isFiltered: boolean
): CommandGroup[] {
  if (isFiltered) {
    if (items.length === 0) {
      return [];
    }
    const contextItems = items.filter((item) => item.contextBoosted);
    const otherItems = items.filter((item) => !item.contextBoosted);
    const groups: CommandGroup[] = [];
    if (contextItems.length > 0) {
      groups.push({ category: 'context', label: 'Context', items: contextItems });
    }
    if (otherItems.length > 0) {
      groups.push({ category: 'navigate', label: 'Commands', items: otherItems });
    }
    return groups;
  }

  const byCategory = new Map<CommandCategory, MatchedCommand[]>();
  for (const item of items) {
    const effectiveCategory: CommandCategory = item.contextBoosted
      ? 'context'
      : item.command.category;
    const bucket = byCategory.get(effectiveCategory);
    if (bucket) {
      bucket.push(item);
    } else {
      byCategory.set(effectiveCategory, [item]);
    }
  }

  const groups: CommandGroup[] = [];
  for (const category of COMMAND_CATEGORY_ORDER) {
    const bucket = byCategory.get(category);
    if (bucket && bucket.length > 0) {
      groups.push({
        category,
        label: COMMAND_CATEGORY_LABELS[category],
        items: bucket,
      });
    }
  }
  return groups;
}
