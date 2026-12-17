import React from 'react';

export function Icon({ name, style }) {
  return (
    <svg className="i" style={style}>
      <use href={`#i-${name}`} />
    </svg>
  );
}
