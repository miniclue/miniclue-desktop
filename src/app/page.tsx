import { Header } from "@/components/header";
import HeroSection from "@/components/hero-section";

export default function Home() {
  return (
    <div>
      <Header authenticated={false} />
      <HeroSection />
    </div>
  );
}
