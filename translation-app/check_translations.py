import json
import re
from collections import Counter

with open('data/ru_translations_pending.json', encoding='utf-8') as f:
    data = json.load(f)

print('Total translations:', len(data))

placeholders = {'{value}', '{level}', '{count}', '{name}', '{slot}', '{group}', '{stat}', '{attr}', '{pool}', '{skill}', '{gem}', '{provider}', '{error}', '{seconds}', '{model}', '{list}', '{from}', '{have}', '{need}', '{max}', '{expected}', '{used}', '{points}', '{tier}', '{pass}', '{passes}', '{done}', '{Итого}', '{Дух}'}

known_english = {'PoB', 'PoE1', 'PoE2', 'JSON', 'URL', 'API', 'Ctrl', 'WARNING', 'ERROR', 'INFO', 'DEBUG'}

remaining_words = Counter()
problem_keys = []

for key, val in data.items():
    if not isinstance(val, str):
        problem_keys.append(f'{key}: not string ({type(val).__name__})')
        continue
    words = re.findall(r'\b[a-zA-Z]{3,}\b', val)
    for word in words:
        if word not in placeholders and word not in known_english and len(word) >= 3:
            remaining_words[word] += 1
            problem_keys.append(f'{key}: "{word}" in "{val}"')

if remaining_words:
    print(f'Found {len(set(remaining_words))} unique English words:')
    for word, count in remaining_words.most_common(40):
        print(f'  {word}: {count}x')
    print(f'Total strings with problems: {len(problem_keys)}')
    for p in problem_keys[:30]:
        print(f'  {p}')
else:
    print('All strings are fully in Russian!')