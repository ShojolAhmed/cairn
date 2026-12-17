interface CairnMarkProps {
  size?: number;
  className?: string;
}

/** The Cairn mark: three balanced stones in warm sand, spruce, and amber. */
export function CairnMark({ size = 28, className }: CairnMarkProps) {
  return (
    <svg
      className={className}
      width={size}
      height={size}
      viewBox="0 0 64 64"
      fill="none"
      aria-hidden="true"
    >
      <rect width="64" height="64" rx="15" fill="#221F1B" />
      <rect x="0.5" y="0.5" width="63" height="63" rx="14.5" stroke="#F4EADB" strokeOpacity="0.1" />
      <ellipse cx="32" cy="51.2" rx="17.5" ry="2.2" fill="#080706" fillOpacity="0.45" />
      <path
        d="M14.75 45.25C14.75 42.25 19.6 40.1 26.75 39.9H37.5C44.6 40.1 49.25 42.25 49.25 45.25C49.25 49 43.75 51.4 32 51.4C20.25 51.4 14.75 49 14.75 45.25Z"
        fill="#E7DCC9"
      />
      <path
        d="M17.6 44.7C18.9 43.1 22.2 42 26.8 41.9H37.4C42 42 45.3 43.1 46.6 44.7"
        stroke="#FBF4E8"
        strokeOpacity="0.45"
        strokeWidth="1.1"
        strokeLinecap="round"
      />
      <path
        d="M20.6 35.1C20.6 32.4 24.9 30.5 32 30.5C39.1 30.5 43.4 32.4 43.4 35.1C43.4 38.25 38.9 40.25 32 40.25C25.1 40.25 20.6 38.25 20.6 35.1Z"
        fill="#5CA696"
      />
      <path
        d="M22.8 34.7C24.5 33.2 27.8 32.2 32 32.2C36.2 32.2 39.5 33.2 41.2 34.7"
        stroke="#B9E0D7"
        strokeOpacity="0.4"
        strokeWidth="0.9"
        strokeLinecap="round"
      />
      <path
        d="M25.9 24.75C25.9 22.5 28.6 21 32 21C35.4 21 38.1 22.5 38.1 24.75C38.1 27.1 35.5 28.6 32 28.6C28.5 28.6 25.9 27.1 25.9 24.75Z"
        fill="#E6AE58"
      />
      <path
        d="M28 24C28.8 23.1 30.1 22.5 32 22.5C33.9 22.5 35.2 23.1 36 24"
        stroke="#FFE7BD"
        strokeOpacity="0.55"
        strokeWidth="0.8"
        strokeLinecap="round"
      />
    </svg>
  );
}
